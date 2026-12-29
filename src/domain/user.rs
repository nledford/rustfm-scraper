/// A Last.fm user's profile facts used by the application.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserProfile {
    pub lastfm_id: Option<String>,
    pub name: String,
    pub play_count: i32,
    pub profile_url: Option<String>,
    pub registered_at: Option<i64>,
}
