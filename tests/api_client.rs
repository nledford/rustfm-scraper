use std::collections::VecDeque;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime};

use rustfm_scraper::application::ports::MusicSource;
use rustfm_scraper::domain::UserProfile;
use rustfm_scraper::infrastructure::lastfm::{ClientTiming, LastFmClient};

struct MockResponse {
    status: u16,
    headers: Vec<(String, String)>,
    body: String,
}

impl MockResponse {
    fn ok(body: String) -> Self {
        Self {
            status: 200,
            headers: Vec::new(),
            body,
        }
    }

    fn error(code: i32, message: &str) -> Self {
        Self::ok(error_json(code, message))
    }

    fn status(status: u16, headers: Vec<(String, String)>, body: String) -> Self {
        Self {
            status,
            headers,
            body,
        }
    }
}

struct MockServer {
    addr: SocketAddr,
    url: String,
    requests: Arc<Mutex<Vec<String>>>,
    count: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl MockServer {
    fn start(responses: Vec<MockResponse>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_thread = Arc::clone(&stop);
        let requests = Arc::new(Mutex::new(Vec::new()));
        let requests_thread = Arc::clone(&requests);
        let count = Arc::new(AtomicUsize::new(0));
        let count_thread = Arc::clone(&count);
        let responses = Arc::new(Mutex::new(VecDeque::from(responses)));

        let handle = thread::spawn(move || {
            while !stop_thread.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = handle_connection(
                            &mut stream,
                            &requests_thread,
                            &count_thread,
                            &responses,
                        );
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(2));
                    }
                    Err(_) => break,
                }
            }
        });

        Self {
            addr,
            url: format!("http://{addr}/2.0/"),
            requests,
            count,
            stop,
            handle: Some(handle),
        }
    }

    fn requests(&self) -> Vec<String> {
        self.requests.lock().unwrap().clone()
    }

    fn count(&self) -> usize {
        self.count.load(Ordering::Relaxed)
    }
}

impl Drop for MockServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = TcpStream::connect(self.addr);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn read_request(stream: &mut TcpStream) -> std::io::Result<String> {
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut request = Vec::new();
    let mut buffer = [0_u8; 4096];
    let header_end = loop {
        let read = stream.read(&mut buffer)?;
        if read == 0 {
            break request
                .windows(4)
                .position(|window| window == b"\r\n\r\n")
                .unwrap_or(request.len());
        }
        request.extend_from_slice(&buffer[..read]);
        if let Some(end) = request.windows(4).position(|window| window == b"\r\n\r\n") {
            break end;
        }
    };
    let headers = String::from_utf8_lossy(&request[..header_end]);
    let content_length = headers
        .lines()
        .filter_map(|line| line.split_once(':'))
        .find_map(|(name, value)| {
            name.eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse::<usize>().ok())
                .flatten()
        })
        .unwrap_or(0);
    while request.len() < header_end + 4 + content_length {
        let read = stream.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        request.extend_from_slice(&buffer[..read]);
    }
    Ok(String::from_utf8_lossy(&request).to_string())
}

fn handle_connection(
    stream: &mut TcpStream,
    requests: &Arc<Mutex<Vec<String>>>,
    count: &Arc<AtomicUsize>,
    responses: &Arc<Mutex<VecDeque<MockResponse>>>,
) -> std::io::Result<()> {
    let request = read_request(stream)?;
    requests.lock().unwrap().push(request);
    count.fetch_add(1, Ordering::Relaxed);
    let response = responses
        .lock()
        .unwrap()
        .pop_front()
        .unwrap_or_else(|| MockResponse::error(11, "service offline"));
    let reason = match response.status {
        200 => "OK",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        _ => "Error",
    };
    let mut head = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
        response.status,
        reason,
        response.body.len()
    );
    for (name, value) in response.headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes())?;
    stream.write_all(response.body.as_bytes())
}

fn user_json() -> String {
    serde_json::json!({
        "user": {
            "id": "user-1",
            "playcount": "12",
            "name": "alice",
            "url": "https://example.invalid/alice",
            "registered": { "unixtime": "100" }
        }
    })
    .to_string()
}

fn error_json(code: i32, message: &str) -> String {
    serde_json::json!({ "error": code, "message": message }).to_string()
}

fn metadata_json(total_pages: &str, total: &str, per_page: &str) -> String {
    serde_json::json!({
        "recenttracks": {
            "@attr": {
                "page": "1",
                "perPage": per_page,
                "user": "alice",
                "total": total,
                "totalPages": total_pages
            },
            "track": []
        }
    })
    .to_string()
}

fn timing() -> ClientTiming {
    ClientTiming {
        min_request_interval: Duration::ZERO,
        retry_base_delay: Duration::ZERO,
        max_attempts: 3,
    }
}

#[tokio::test]
async fn sends_user_agent_and_percent_encodes_username_and_key() {
    let server = MockServer::start(vec![MockResponse::ok(user_json())]);
    let client = LastFmClient::with_timing("key&secret", &server.url, timing()).unwrap();

    let profile = client.fetch_profile("a&b=c?d #é").await.unwrap();
    assert_eq!(profile.name, "alice");

    let requests = server.requests();
    assert_eq!(requests.len(), 1);
    let request = &requests[0];
    let lower = request.to_ascii_lowercase();
    assert!(lower.contains("user-agent: rustfm-scraper/"));
    assert!(lower.contains("(+https://github.com/nledford/rustfm-scraper)"));
    let request_line = request.lines().next().unwrap();
    assert!(request_line.contains("user=a%26b%3Dc%3Fd"));
    assert!(request_line.contains("api_key=key%26secret"));
    assert!(!request_line.contains("a&b=c?d"));
}

#[tokio::test]
async fn api_key_is_redacted_from_api_http_json_and_transport_errors() {
    for response in [
        MockResponse::error(10, "Invalid API key"),
        MockResponse::status(500, Vec::new(), "server error".into()),
        MockResponse::ok("not json".into()),
    ] {
        let server = MockServer::start(vec![response]);
        let client = LastFmClient::with_timing("secret-key", &server.url, timing()).unwrap();
        let error = client.fetch_profile("alice").await.unwrap_err().to_string();
        assert!(!error.contains("secret-key"), "{error}");
    }

    let unreachable =
        LastFmClient::with_timing("secret-key", "http://127.0.0.1:1/2.0/", timing()).unwrap();
    let error = unreachable
        .fetch_profile("alice")
        .await
        .unwrap_err()
        .to_string();
    assert!(!error.contains("secret-key"));
}

#[tokio::test]
async fn transient_api_errors_retry_and_fatal_errors_do_not() {
    for code in [8, 11, 16, 29] {
        let server = MockServer::start(vec![
            MockResponse::error(code, "transient"),
            MockResponse::ok(user_json()),
        ]);
        let client = LastFmClient::with_timing("secret-key", &server.url, timing()).unwrap();
        assert!(client.fetch_profile("alice").await.is_ok(), "code {code}");
        assert_eq!(server.count(), 2, "code {code}");
    }

    for code in [10, 26, 27, 32, 33] {
        let server = MockServer::start(vec![MockResponse::error(code, "fatal")]);
        let client = LastFmClient::with_timing("secret-key", &server.url, timing()).unwrap();
        assert!(client.fetch_profile("alice").await.is_err(), "code {code}");
        assert_eq!(server.count(), 1, "code {code}");
    }
}

#[tokio::test]
async fn retries_http_429_5xx_and_honors_retry_after_seconds_and_http_date() {
    let server = MockServer::start(vec![
        MockResponse::status(500, Vec::new(), "temporary".into()),
        MockResponse::ok(user_json()),
    ]);
    let client = LastFmClient::with_timing("secret-key", &server.url, timing()).unwrap();
    assert!(client.fetch_profile("alice").await.is_ok());
    assert_eq!(server.count(), 2);

    let start = Instant::now();
    let server = MockServer::start(vec![
        MockResponse::status(
            429,
            vec![("Retry-After".into(), "1".into())],
            "slow down".into(),
        ),
        MockResponse::ok(user_json()),
    ]);
    let client = LastFmClient::with_timing("secret-key", &server.url, timing()).unwrap();
    assert!(client.fetch_profile("alice").await.is_ok());
    assert!(start.elapsed() >= Duration::from_millis(900));
    assert_eq!(server.count(), 2);

    let retry_at = SystemTime::now() + Duration::from_secs(1);
    let http_date = httpdate::fmt_http_date(retry_at);
    let server = MockServer::start(vec![
        MockResponse::status(
            429,
            vec![("Retry-After".into(), http_date)],
            "slow down".into(),
        ),
        MockResponse::ok(user_json()),
    ]);
    let client = LastFmClient::with_timing("secret-key", &server.url, timing()).unwrap();
    assert!(client.fetch_profile("alice").await.is_ok());
    assert_eq!(server.count(), 2);
}

#[tokio::test]
async fn rate_limiter_spaces_requests() {
    let server = MockServer::start(vec![
        MockResponse::ok(user_json()),
        MockResponse::ok(user_json()),
    ]);
    let client = LastFmClient::with_timing(
        "secret-key",
        &server.url,
        ClientTiming {
            min_request_interval: Duration::from_millis(50),
            retry_base_delay: Duration::ZERO,
            max_attempts: 1,
        },
    )
    .unwrap();

    let start = Instant::now();
    client.fetch_profile("alice").await.unwrap();
    client.fetch_profile("alice").await.unwrap();
    assert!(start.elapsed() >= Duration::from_millis(40));
    assert_eq!(server.count(), 2);
}

#[tokio::test]
async fn recent_tracks_encodes_user_and_pagination_and_rejects_bad_pages() {
    let server = MockServer::start(vec![
        MockResponse::ok(metadata_json("1", "1", "50")),
        MockResponse::ok(metadata_json("1", "0", "50")),
    ]);
    let client = LastFmClient::with_timing("key&secret", &server.url, timing()).unwrap();
    let user = UserProfile {
        lastfm_id: Some("user-1".into()),
        name: "a&b=c?d #é".into(),
        play_count: 1,
        profile_url: None,
        registered_at: None,
    };
    let fetched = client
        .fetch_recent_tracks(&user, 1, 50, 10, 20, 100)
        .await
        .unwrap();
    assert_eq!(fetched.pages_fetched, 1);
    let requests = server.requests();
    assert_eq!(requests.len(), 2);
    let first = requests[0].lines().next().unwrap();
    assert!(first.contains("user=a%26b%3Dc%3Fd"));
    assert!(first.contains("extended=1"));
    assert!(first.contains("limit=50"));
    assert!(first.contains("from=10"));
    assert!(first.contains("to=20"));
    assert!(requests[1].lines().next().unwrap().contains("page=1"));

    let server = MockServer::start(vec![MockResponse::ok(metadata_json("100000", "1", "200"))]);
    let client = LastFmClient::with_timing("secret-key", &server.url, timing()).unwrap();
    assert!(
        client
            .fetch_recent_tracks(&user, 1, 50, 10, 20, 100)
            .await
            .is_err()
    );
    assert_eq!(server.count(), 1);

    let server = MockServer::start(vec![MockResponse::ok(metadata_json("1", "1", "1000"))]);
    let client = LastFmClient::with_timing("secret-key", &server.url, timing()).unwrap();
    assert!(
        client
            .fetch_recent_tracks(&user, 1, 50, 10, 20, 100)
            .await
            .is_err()
    );
    assert_eq!(server.count(), 1);
}
