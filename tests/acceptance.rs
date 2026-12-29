//! Runs the scenarios in `features/` against the built CLI binary.

use std::fs;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use cucumber::{World, given, then, when};

static NEXT_SCENARIO: AtomicU64 = AtomicU64::new(0);

struct MockServer {
    addr: SocketAddr,
    url: String,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for MockServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MockServer")
            .field("url", &self.url)
            .finish()
    }
}

impl MockServer {
    fn start(scrobbles: usize) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let addr = listener.local_addr().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_thread = stop.clone();

        let handle = thread::spawn(move || {
            while !stop_thread.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = handle_request(&mut stream, scrobbles);
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });

        Self {
            addr,
            url: format!("http://{addr}/"),
            stop,
            handle: Some(handle),
        }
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

fn handle_request(stream: &mut TcpStream, scrobbles: usize) -> std::io::Result<()> {
    let mut buffer = [0_u8; 8192];
    let read = stream.read(&mut buffer)?;
    let request = String::from_utf8_lossy(&buffer[..read]);
    let body = if request.contains("method=user.getInfo") {
        user_json(scrobbles)
    } else {
        recent_tracks_json(scrobbles)
    };
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    );
    stream.write_all(response.as_bytes())
}

fn user_json(scrobbles: usize) -> String {
    serde_json::json!({
        "user": {
            "playlists": "0",
            "playcount": scrobbles.to_string(),
            "gender": "n",
            "name": "tester",
            "subscriber": "0",
            "url": "https://example.invalid/tester",
            "country": "",
            "registered": { "unixtime": "0" },
            "type": "user",
            "age": "0",
            "realname": ""
        }
    })
    .to_string()
}

fn recent_tracks_json(scrobbles: usize) -> String {
    let tracks: Vec<_> = (0..scrobbles)
        .map(|index| {
            let timestamp = 1_609_502_400_i64 + index as i64 * 86_400;
            let title = if index == 0 { "First" } else { "Second" };
            let mbid = if index == 0 {
                "11111111-1111-1111-1111-111111111111"
            } else {
                ""
            };
            serde_json::json!({
                "artist": { "url": "", "mbid": "", "name": "Artist" },
                "album": { "mbid": "", "#text": "Album" },
                "streamable": "0",
                "date": { "uts": timestamp.to_string(), "#text": "" },
                "name": title,
                "mbid": mbid,
                "loved": "0"
            })
        })
        .collect();
    serde_json::json!({
        "recenttracks": {
            "@attr": {
                "page": "1",
                "perPage": "200",
                "user": "tester",
                "total": scrobbles.to_string(),
                "totalPages": "1"
            },
            "track": tracks
        }
    })
    .to_string()
}

#[derive(Debug, World)]
#[world(init = Self::new)]
struct CliWorld {
    root: PathBuf,
    config_home: PathBuf,
    work_dir: PathBuf,
    server: Option<MockServer>,
    status: Option<i32>,
    output: String,
}

impl CliWorld {
    fn new() -> Self {
        let id = NEXT_SCENARIO.fetch_add(1, Ordering::Relaxed);
        let root =
            std::env::temp_dir().join(format!("rustfm-scraper-bdd-{}-{id}", std::process::id()));
        let config_home = root.join("config");
        let work_dir = root.join("work");
        fs::create_dir_all(&config_home).unwrap();
        fs::create_dir_all(&work_dir).unwrap();

        Self {
            root,
            config_home,
            work_dir,
            server: None,
            status: None,
            output: String::new(),
        }
    }

    fn config_path(&self) -> PathBuf {
        #[cfg(target_os = "macos")]
        {
            self.root
                .join("home/Library/Application Support/rustfm_scraper/config.json")
        }
        #[cfg(not(target_os = "macos"))]
        {
            self.config_home.join("rustfm_scraper/config.json")
        }
    }

    fn write_config(&self, username: &str, format: &str, api_key: &str) {
        let path = self.config_path();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let storage_format = match format {
            "CSV" => "Csv",
            "JSON" => "Json",
            "Sqlite" => "Sqlite",
            other => panic!("unknown storage format {other:?}"),
        };
        let config = serde_json::json!({
            "api_key": api_key,
            "default_username": username,
            "storage_format": storage_format,
        });
        fs::write(path, serde_json::to_string_pretty(&config).unwrap()).unwrap();
    }

    fn run(&mut self, command_line: &str) {
        let args = command_line.split_whitespace();
        let mut command = Command::new(env!("CARGO_BIN_EXE_rustfm-scraper"));
        command
            .args(args)
            .current_dir(&self.work_dir)
            .env("XDG_CONFIG_HOME", &self.config_home)
            .env("HOME", self.root.join("home"))
            .env("RUSTFM_DATA_DIR", &self.work_dir)
            .env("RUSTFM_TIMEZONE", "UTC")
            .env_remove("RUSTFM_API_URL");
        if let Some(server) = &self.server {
            command.env("RUSTFM_API_URL", &server.url);
        }
        let output = command.output().expect("failed to run rustfm-scraper");
        self.status = output.status.code();
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        self.output = format!("{stdout}{stderr}");
    }
}

impl Drop for CliWorld {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn write_json_scrobbles(path: &Path) {
    let export = serde_json::json!({
        "schema_version": 1,
        "scrobbles": [
            {
                "schema_version": 1,
                "timestamp_utc": 1_609_502_400_i64,
                "title": "First",
                "artist": "Artist",
                "album": "Album",
                "track_mbid": null,
                "artist_mbid": null,
                "album_mbid": null,
                "track_url": null,
                "artist_url": null,
                "album_url": null,
                "track_loved": false,
                "track_loved_observed_at_utc": "2021-01-10T12:00:00Z",
                "source": "lastfm",
                "fetched_at_utc": "2021-01-10T12:00:00Z"
            },
            {
                "schema_version": 1,
                "timestamp_utc": 1_610_280_000_i64,
                "title": "Second",
                "artist": "Artist",
                "album": "Album",
                "track_mbid": null,
                "artist_mbid": null,
                "album_mbid": null,
                "track_url": null,
                "artist_url": null,
                "album_url": null,
                "track_loved": true,
                "track_loved_observed_at_utc": "2021-01-10T12:00:00Z",
                "source": "lastfm",
                "fetched_at_utc": "2021-01-10T12:00:00Z"
            }
        ]
    });
    fs::write(path, serde_json::to_string_pretty(&export).unwrap()).unwrap();
}

fn write_csv_scrobbles(path: &Path) {
    let csv = "\
schema_version,timestamp_utc,title,artist,album,track_mbid,artist_mbid,album_mbid,track_url,artist_url,album_url,track_loved,track_loved_observed_at_utc,source,fetched_at_utc
1,1609502400,First,Artist,Album,,,,,,,false,2021-01-10T12:00:00Z,lastfm,2021-01-10T12:00:00Z
1,1610280000,Second,Artist,Album,,,,,,,true,2021-01-10T12:00:00Z,lastfm,2021-01-10T12:00:00Z
";
    fs::write(path, csv).unwrap();
}

#[given(expr = "a saved configuration for {string} using {word} with API key {string}")]
fn saved_configuration(world: &mut CliWorld, username: String, format: String, api_key: String) {
    world.write_config(&username, &format, &api_key);
}

#[given(expr = "a saved scrobbles file {string} with {int} scrobbles in January 2021")]
fn saved_json_scrobbles(world: &mut CliWorld, filename: String, _count: usize) {
    write_json_scrobbles(&world.work_dir.join(filename));
}

#[given(expr = "a saved CSV scrobbles file {string} with {int} scrobbles in January 2021")]
fn saved_csv_scrobbles(world: &mut CliWorld, filename: String, _count: usize) {
    write_csv_scrobbles(&world.work_dir.join(filename));
}

#[given(expr = "the Last.fm API is available with {int} scrobbles")]
fn lastfm_api_available(world: &mut CliWorld, scrobbles: usize) {
    world.server = Some(MockServer::start(scrobbles));
}

#[when(expr = "the owner runs {string}")]
fn runs_command(world: &mut CliWorld, command_line: String) {
    world.run(&command_line);
}

#[then("the command succeeds")]
fn command_succeeds(world: &mut CliWorld) {
    assert_eq!(
        world.status,
        Some(0),
        "command failed; output:\n{}",
        world.output
    );
}

fn koito_export_dir(world: &CliWorld) -> PathBuf {
    world.work_dir.join("exports").join("koito")
}

fn koito_export_files(world: &CliWorld) -> Vec<PathBuf> {
    let dir = koito_export_dir(world);
    if !dir.exists() {
        return Vec::new();
    }
    let mut files = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.contains("koito"))
        })
        .collect::<Vec<_>>();
    files.sort();
    files
}

#[then(expr = "the Koito export directory contains {int} Koito file(s)")]
fn koito_export_file_count(world: &mut CliWorld, count: usize) {
    let files = koito_export_files(world);
    assert_eq!(
        files.len(),
        count,
        "unexpected Koito export files: {files:?}"
    );
}

#[then(expr = "the Koito export contains {int} listens")]
fn koito_export_listen_count(world: &mut CliWorld, count: usize) {
    let files = koito_export_files(world);
    let file = files.last().expect("expected a Koito export file");
    let payload: serde_json::Value = serde_json::from_slice(&fs::read(file).unwrap()).unwrap();
    assert_eq!(
        payload["listens"].as_array().unwrap().len(),
        count,
        "unexpected Koito export payload: {payload}"
    );
}

#[then(expr = "the output contains {string}")]
fn output_contains(world: &mut CliWorld, expected: String) {
    assert!(
        world.output.contains(&expected),
        "output did not contain {expected:?}:\n{}",
        world.output
    );
}

#[then(expr = "the output does not contain {string}")]
fn output_does_not_contain(world: &mut CliWorld, unexpected: String) {
    assert!(
        !world.output.contains(&unexpected),
        "output unexpectedly contained {unexpected:?}:\n{}",
        world.output
    );
}

#[then(expr = "the file {string} exists")]
fn file_exists(world: &mut CliWorld, filename: String) {
    let path = world.work_dir.join(&filename);
    assert!(path.exists(), "expected {filename:?} to exist");
}

#[then("the saved configuration file does not exist")]
fn config_file_does_not_exist(world: &mut CliWorld) {
    assert!(!world.config_path().exists());
}

#[then(expr = "the file {string} does not exist")]
fn file_does_not_exist(world: &mut CliWorld, filename: String) {
    let path = world.work_dir.join(&filename);
    assert!(!path.exists(), "expected {filename:?} not to exist");
}

#[then(expr = "the file {string} contains {string}")]
fn file_contains(world: &mut CliWorld, filename: String, expected: String) {
    let path = world.work_dir.join(&filename);
    let contents = fs::read_to_string(&path)
        .unwrap_or_else(|err| panic!("could not read {filename:?}: {err}"));
    assert!(
        contents.contains(&expected),
        "{filename:?} did not contain {expected:?}:\n{contents}"
    );
}

#[tokio::main]
async fn main() {
    if std::env::args().any(|arg| arg == "--list") {
        return;
    }

    CliWorld::cucumber()
        .fail_on_skipped()
        .run_and_exit(concat!(env!("CARGO_MANIFEST_DIR"), "/features"))
        .await;
}
