//! ATProto OAuth/keyring integration and DPoP-based teal.fm publishing.
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use async_trait::async_trait;
use jacquard::client::Agent;
use jacquard::common::http_client::HttpClient;
use jacquard::common::session::{SessionHint, SessionKey, SessionSelector, SessionStoreError};
use jacquard::common::types::did::Did;
use jacquard::common::types::ident::AtIdentifier;
use jacquard::common::types::nsid::Nsid;
use jacquard::common::types::recordkey::RecordKey;
use jacquard::common::types::value::to_data;
use jacquard::common::xrpc::XrpcClient;
use jacquard::common::xrpc::atproto::PutRecord;
use jacquard::identity::JacquardResolver;
use jacquard::oauth::atproto::AtprotoClientMetadata;
use jacquard::oauth::authstore::{ClientAuthStore, OAuthSessionMatch};
use jacquard::oauth::client::{OAuthClient, OAuthSession};
use jacquard::oauth::loopback::LoopbackConfig;
use jacquard::oauth::scopes::Scopes;
use jacquard::oauth::session::ClientData;
use jacquard::oauth::session::{AuthRequestData, ClientSessionData};
use jacquard::oauth::types::AuthorizeOptions;
use reqwest::Url;
use serde::{Deserialize, Serialize};

use crate::application::export::ExportItem;
use crate::application::ports::{
    BatchReceipt, CredentialStore, Destination, DestinationDescriptor, DestinationError,
    DestinationRunContext, ExportStatus,
};
use crate::infrastructure::credentials::KeyringCredentialStore;
use crate::infrastructure::destinations::teal::{
    COLLECTION, TealPlay, deterministic_rkey, teal_play,
};

const OAUTH_STATE_KEY: &str = "teal-oauth-state";
const TEAL_SCOPE_COLLECTION: &str = "fm.teal.feed.play";
const TEAL_MAX_ATTEMPTS: u32 = 5;

#[derive(Clone)]
/// Adapter from `jacquard`'s minimal HTTP client trait to the project's reqwest client.
pub struct ReqwestHttp(reqwest::Client);

impl HttpClient for ReqwestHttp {
    type Error = reqwest::Error;

    async fn send_http(
        &self,
        request: http::Request<Vec<u8>>,
    ) -> std::result::Result<http::Response<Vec<u8>>, Self::Error> {
        let (parts, body) = request.into_parts();
        let mut req = self
            .0
            .request(parts.method, parts.uri.to_string())
            .body(body);
        for (name, value) in parts.headers.iter() {
            req = req.header(name.as_str(), value.as_bytes());
        }
        let response = req.send().await?;
        let mut builder = http::Response::builder().status(response.status());
        for (name, value) in response.headers().iter() {
            builder = builder.header(name.as_str(), value.as_bytes());
        }
        Ok(builder
            .body(response.bytes().await?.to_vec())
            .expect("response builder"))
    }
}

type TealOAuthSession = OAuthSession<JacquardResolver<ReqwestHttp>, KeyringAuthStore>;
type TealAgent = Agent<TealOAuthSession>;

#[derive(Debug, Clone, Serialize, Deserialize)]
enum StoredOAuth {
    Session(Box<ClientSessionData>),
    AuthRequest(Box<AuthRequestData>),
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct StoredOAuthState {
    entries: BTreeMap<String, StoredOAuth>,
}

/// Stores jacquard OAuth sessions and pending authorization requests in the OS keyring.
///
/// The entire state map is encrypted/protected by the OS credential store; no token,
/// refresh token, or DPoP private key is written to SQLite, config, or logs.
#[derive(Clone)]
pub struct KeyringAuthStore {
    credentials: Arc<dyn CredentialStore>,
    lock: Arc<tokio::sync::Mutex<()>>,
}

impl KeyringAuthStore {
    pub fn new(credentials: Arc<dyn CredentialStore>) -> Self {
        Self {
            credentials,
            lock: Arc::new(tokio::sync::Mutex::new(())),
        }
    }

    pub fn keyring() -> Self {
        Self::new(Arc::new(KeyringCredentialStore::new()))
    }

    fn session_key(did: &Did<impl jacquard::BosStr + Send + Sync>, session_id: &str) -> String {
        format!("session:{}:{}", did.as_str(), session_id)
    }

    fn auth_key(state: &str) -> String {
        format!("auth:{state}")
    }

    fn load(&self) -> Result<StoredOAuthState, SessionStoreError> {
        let Some(raw) = self
            .credentials
            .get(OAUTH_STATE_KEY)
            .map_err(|err| SessionStoreError::Other(err.into()))?
        else {
            return Ok(StoredOAuthState::default());
        };
        serde_json::from_str(&raw).map_err(|err| SessionStoreError::Other(Box::new(err)))
    }

    fn save(&self, state: &StoredOAuthState) -> Result<(), SessionStoreError> {
        let raw =
            serde_json::to_string(state).map_err(|err| SessionStoreError::Other(Box::new(err)))?;
        self.credentials
            .set(OAUTH_STATE_KEY, &raw)
            .map_err(|err| SessionStoreError::Other(err.into()))
    }
}

impl ClientAuthStore for KeyringAuthStore {
    async fn get_session<D: jacquard::BosStr + Send + Sync>(
        &self,
        did: &Did<D>,
        session_id: &str,
    ) -> Result<Option<ClientSessionData>, SessionStoreError> {
        let _guard = self.lock.lock().await;
        let state = self.load()?;
        Ok(
            match state.entries.get(&Self::session_key(did, session_id)) {
                Some(StoredOAuth::Session(session)) => Some((**session).clone()),
                _ => None,
            },
        )
    }

    async fn upsert_session(&self, session: ClientSessionData) -> Result<(), SessionStoreError> {
        let _guard = self.lock.lock().await;
        let mut state = self.load()?;
        let key = Self::session_key(&session.account_did, &session.session_id);
        state
            .entries
            .insert(key, StoredOAuth::Session(Box::new(session)));
        self.save(&state)
    }

    async fn delete_session<D: jacquard::BosStr + Send + Sync>(
        &self,
        did: &Did<D>,
        session_id: &str,
    ) -> Result<(), SessionStoreError> {
        let _guard = self.lock.lock().await;
        let mut state = self.load()?;
        state.entries.remove(&Self::session_key(did, session_id));
        self.save(&state)
    }

    async fn get_auth_req_info(
        &self,
        state: &str,
    ) -> Result<Option<AuthRequestData>, SessionStoreError> {
        let _guard = self.lock.lock().await;
        let stored = self.load()?;
        Ok(match stored.entries.get(&Self::auth_key(state)) {
            Some(StoredOAuth::AuthRequest(auth)) => Some((**auth).clone()),
            _ => None,
        })
    }

    async fn save_auth_req_info(
        &self,
        auth_req_info: &AuthRequestData,
    ) -> Result<(), SessionStoreError> {
        let _guard = self.lock.lock().await;
        let mut state = self.load()?;
        state.entries.insert(
            Self::auth_key(auth_req_info.state.as_ref()),
            StoredOAuth::AuthRequest(Box::new(auth_req_info.clone())),
        );
        self.save(&state)
    }

    async fn delete_auth_req_info(&self, state: &str) -> Result<(), SessionStoreError> {
        let _guard = self.lock.lock().await;
        let mut stored = self.load()?;
        stored.entries.remove(&Self::auth_key(state));
        self.save(&stored)
    }

    async fn list_session_keys(&self) -> Result<Vec<SessionKey>, SessionStoreError> {
        let _guard = self.lock.lock().await;
        let state = self.load()?;
        let mut keys = state
            .entries
            .values()
            .filter_map(|entry| match entry {
                StoredOAuth::Session(session) => Some(SessionKey::new(
                    session.account_did.clone(),
                    session.session_id.clone(),
                )),
                StoredOAuth::AuthRequest(_) => None,
            })
            .collect::<Vec<_>>();
        keys.sort();
        Ok(keys)
    }
}

impl SessionSelector<OAuthSessionMatch> for KeyringAuthStore {
    type Error = SessionStoreError;

    async fn select_session<Str: jacquard::BosStr + Send + Sync>(
        &self,
        hint: &SessionHint<Str>,
    ) -> Result<Option<OAuthSessionMatch>, Self::Error> {
        match hint {
            SessionHint::Any => {
                let Some(key) = self.list_session_keys().await?.into_iter().next() else {
                    return Ok(None);
                };
                self.match_for_key(key).await
            }
            SessionHint::Did(did) => {
                for key in self.list_session_keys().await? {
                    if key.did.as_str() == did.as_ref()
                        && let Some(matched) = self.match_for_key(key).await?
                    {
                        return Ok(Some(matched));
                    }
                }
                Ok(None)
            }
            SessionHint::Handle(_) | SessionHint::Identifier(_) => Ok(None),
            SessionHint::Key(key) => self.match_for_key(key.clone()).await,
        }
    }
}

impl KeyringAuthStore {
    async fn match_for_key(
        &self,
        key: SessionKey,
    ) -> Result<Option<OAuthSessionMatch>, SessionStoreError> {
        let session = self.get_session(&key.did, key.session_id.as_str()).await?;
        Ok(session.map(|session| OAuthSessionMatch { key, session }))
    }
}

fn teal_scopes() -> Result<Scopes<jacquard::deps::smol_str::SmolStr>> {
    let scopes = Scopes::builder()
        .atproto()
        .repo_create(TEAL_SCOPE_COLLECTION)?
        .build()?;
    Ok(scopes)
}

fn oauth_client(
    store: KeyringAuthStore,
) -> Result<OAuthClient<JacquardResolver<ReqwestHttp>, KeyringAuthStore>> {
    let scopes = teal_scopes()?;
    let config = AtprotoClientMetadata::new_localhost(None, Some(scopes));
    let client_data = ClientData::new_public(config);
    Ok(OAuthClient::new(
        store,
        client_data,
        ReqwestHttp(reqwest::Client::new()),
    ))
}

/// Login or resume a teal.fm OAuth session, returning an agent and account identity.
pub async fn login_or_resume(
    login_hint: Option<&str>,
    store: KeyringAuthStore,
) -> Result<(TealAgent, String, String)> {
    let oauth = oauth_client(store)?;
    let hint = SessionHint::from_optional_input(login_hint);
    let Some(session) = oauth
        .resume_or_login_with_local_server(
            &hint,
            AuthorizeOptions::default(),
            LoopbackConfig::default(),
        )
        .await
        .context("teal.fm OAuth login failed")?
    else {
        bail!(
            "no teal.fm OAuth session found; pass --did or set RUSTFM_TEAL_DID to log in with the browser"
        );
    };
    let (did, pds) = {
        let data = session.data.read().await;
        (data.account_did.to_string(), data.host_url.to_string())
    };
    let agent: TealAgent = Agent::from(session);
    Ok((agent, did, pds))
}

/// Log out the stored teal.fm OAuth session and revoke its token when possible.
pub async fn logout(store: KeyringAuthStore) -> Result<bool> {
    let oauth = oauth_client(store)?;
    let Some(session) = oauth
        .resume_or_login_with_local_server(
            &SessionHint::<&str>::Any,
            AuthorizeOptions::default(),
            LoopbackConfig::default(),
        )
        .await
        .context("teal.fm OAuth logout failed")?
    else {
        return Ok(false);
    };
    session
        .logout()
        .await
        .context("teal.fm OAuth logout failed")?;
    Ok(true)
}

/// Publishes teal.fm records through a DPoP-bound ATProto OAuth session.
pub struct TealOAuthDestination {
    agent: TealAgent,
    did: String,
    pds_url: Url,
}

impl TealOAuthDestination {
    pub fn new(agent: TealAgent, did: impl Into<String>, pds_url: &str) -> Result<Self> {
        let pds_url = Url::parse(pds_url).context("Invalid teal.fm PDS URL")?;
        if !matches!(pds_url.scheme(), "http" | "https") {
            bail!("teal.fm PDS URL must use http or https");
        }
        let did = did.into();
        if did.trim().is_empty() {
            bail!("teal.fm DID must not be empty");
        }
        Ok(Self {
            agent,
            did,
            pds_url,
        })
    }

    fn account_key(&self) -> String {
        format!(
            "{}:{}",
            self.did,
            self.pds_url.origin().ascii_serialization()
        )
    }

    fn redact(&self, message: &str) -> String {
        if message.contains("Bearer ") || message.contains("DPoP ") {
            "[REDACTED]".to_string()
        } else {
            message.to_string()
        }
    }

    async fn put_record(&self, item: &ExportItem) -> Result<(), DestinationError> {
        let rkey = deterministic_rkey(item);
        let record: TealPlay = teal_play(item)?;
        let data = to_data(&record).map_err(|err| {
            DestinationError::new(
                "serialization",
                format!("teal.fm record serialization failed: {err}"),
                false,
            )
        })?;
        let request = PutRecord {
            collection: Nsid::new_static(COLLECTION)
                .map_err(|err| DestinationError::new("configuration", err.to_string(), false))?,
            record: data,
            repo: AtIdentifier::new_owned(&self.did)
                .map_err(|err| DestinationError::new("configuration", err.to_string(), false))?,
            rkey: RecordKey::any_owned(rkey)
                .map_err(|err| DestinationError::new("configuration", err.to_string(), false))?,
            swap_commit: None,
            swap_record: None,
            validate: None,
        };
        let mut last_error = None;
        for attempt in 0..TEAL_MAX_ATTEMPTS {
            let result = self.agent.send(request.clone()).await;
            match result {
                Ok(response) => {
                    let status = response.status();
                    if status.is_success() {
                        return Ok(());
                    }
                    let body = String::from_utf8_lossy(response.buffer())
                        .chars()
                        .take(300)
                        .collect::<String>();
                    let message =
                        self.redact(&format!("teal.fm PDS returned HTTP {status}: {body}"));
                    let error = DestinationError::new(
                        format!("http_{}", status.as_u16()),
                        message,
                        status.as_u16() == 429 || status.is_server_error(),
                    );
                    if error.retryable && attempt + 1 < TEAL_MAX_ATTEMPTS {
                        last_error = Some(error);
                        tokio::time::sleep(Duration::from_millis(100 * (attempt as u64 + 1))).await;
                        continue;
                    }
                    return Err(error);
                }
                Err(err) => {
                    let error = DestinationError::new(
                        "transport",
                        self.redact(&format!("teal.fm request failed: {err}")),
                        true,
                    );
                    if attempt + 1 < TEAL_MAX_ATTEMPTS {
                        last_error = Some(error);
                        tokio::time::sleep(Duration::from_millis(100 * (attempt as u64 + 1))).await;
                        continue;
                    }
                    return Err(error);
                }
            }
        }
        Err(last_error
            .unwrap_or_else(|| DestinationError::new("transport", "teal.fm request failed", true)))
    }
}

#[async_trait(?Send)]
impl Destination for TealOAuthDestination {
    fn descriptor(&self) -> DestinationDescriptor {
        DestinationDescriptor {
            id: "teal".to_string(),
            display_name: "teal.fm (ATProto OAuth)".to_string(),
            account_key: self.account_key(),
            batch_size: 200,
            public: true,
        }
    }

    async fn begin(&self, _context: &DestinationRunContext) -> Result<()> {
        Ok(())
    }

    async fn write_batch(&self, items: &[ExportItem]) -> Result<BatchReceipt, DestinationError> {
        if items.is_empty() {
            return Ok(BatchReceipt::default());
        }
        let mut remote_keys = std::collections::HashMap::new();
        for item in items {
            let rkey = deterministic_rkey(item);
            self.put_record(item).await?;
            remote_keys.insert(item.source_id, rkey);
        }
        Ok(BatchReceipt {
            accepted: items.iter().map(|item| item.source_id).collect(),
            remote_keys,
            failures: Vec::new(),
        })
    }

    async fn finish(&self, _context: &DestinationRunContext, _status: ExportStatus) -> Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::Mutex;

    use jacquard::common::deps::fluent_uri::Uri;
    use jacquard::oauth::scopes::Scopes;
    use jacquard::oauth::session::DpopClientData;
    use jacquard::oauth::types::{OAuthTokenType, TokenSet};

    #[derive(Default)]
    struct MemoryCredentials {
        values: Mutex<HashMap<String, String>>,
    }

    impl CredentialStore for MemoryCredentials {
        fn get(&self, key: &str) -> Result<Option<String>> {
            Ok(self.values.lock().unwrap().get(key).cloned())
        }
        fn set(&self, key: &str, value: &str) -> Result<()> {
            self.values
                .lock()
                .unwrap()
                .insert(key.to_string(), value.to_string());
            Ok(())
        }
        fn delete(&self, key: &str) -> Result<()> {
            self.values.lock().unwrap().remove(key);
            Ok(())
        }
    }

    fn session() -> ClientSessionData {
        let did: Did = Did::new_static("did:plc:alice").unwrap();
        ClientSessionData {
            account_did: did.clone(),
            session_id: "s1".into(),
            host_url: Uri::parse("https://pds.example.com").unwrap().to_owned(),
            authserver_url: "https://issuer.example.com".into(),
            authserver_token_endpoint: "https://issuer.example.com/token".into(),
            authserver_revocation_endpoint: None,
            scopes: Scopes::empty(),
            dpop_data: DpopClientData {
                dpop_key: jacquard::oauth::utils::generate_key(&["ES256"]).unwrap(),
                dpop_authserver_nonce: "".into(),
                dpop_host_nonce: "".into(),
            },
            token_set: TokenSet {
                iss: "https://issuer.example.com".into(),
                sub: did,
                aud: "https://pds.example.com".into(),
                scope: None,
                refresh_token: Some("refresh-secret".into()),
                access_token: "access-secret".into(),
                token_type: OAuthTokenType::DPoP,
                expires_at: None,
            },
            resolved_scopes: None,
        }
    }

    #[tokio::test]
    async fn oauth_store_persists_sessions_through_credential_store() {
        let credentials = Arc::new(MemoryCredentials::default());
        let store = KeyringAuthStore::new(credentials.clone());
        let data = session();
        store.upsert_session(data.clone()).await.unwrap();

        let did: Did = Did::new_static("did:plc:alice").unwrap();
        let loaded = store
            .get_session(&did, "s1")
            .await
            .unwrap()
            .expect("session");
        assert_eq!(loaded.token_set.access_token, "access-secret");
        assert_eq!(store.list_session_keys().await.unwrap().len(), 1);

        store.delete_session(&did, "s1").await.unwrap();
        assert!(store.list_session_keys().await.unwrap().is_empty());
    }

    #[test]
    fn oauth_scope_is_minimal_teal_create_scope() {
        let scopes = teal_scopes().unwrap().to_normalized_string();
        assert!(scopes.contains("atproto"));
        assert!(scopes.contains("repo:fm.teal.feed.play?action=create"));
        assert!(!scopes.contains("transition:generic"));
    }
}
