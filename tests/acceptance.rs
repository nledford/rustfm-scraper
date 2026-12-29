//! Runs the scenarios in `features/` against the built CLI binary.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use cucumber::{World, given, then, when};

static NEXT_SCENARIO: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, World)]
#[world(init = Self::new)]
struct CliWorld {
    root: PathBuf,
    config_home: PathBuf,
    work_dir: PathBuf,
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
        let output = Command::new(env!("CARGO_BIN_EXE_rustfm-scraper"))
            .args(args)
            .current_dir(&self.work_dir)
            .env("XDG_CONFIG_HOME", &self.config_home)
            .env("HOME", self.root.join("home"))
            .output()
            .expect("failed to run rustfm-scraper");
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
    let scrobbles = serde_json::json!([
        {
            "title": "First",
            "artist": "Artist",
            "album": "Album",
            "loved": false,
            "datetime_local": "2021-01-01T12:00:00+00:00",
            "timestamp_utc": 1_609_502_400_i64
        },
        {
            "title": "Second",
            "artist": "Artist",
            "album": "Album",
            "loved": true,
            "datetime_local": "2021-01-10T12:00:00+00:00",
            "timestamp_utc": 1_610_280_000_i64
        }
    ]);
    fs::write(path, serde_json::to_string_pretty(&scrobbles).unwrap()).unwrap();
}

fn write_csv_scrobbles(path: &Path) {
    let csv = "\
title,artist,album,loved,datetime_local,timestamp_utc
First,Artist,Album,false,2021-01-01T12:00:00+00:00,1609502400
Second,Artist,Album,true,2021-01-10T12:00:00+00:00,1610280000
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

#[given(expr = "an older CSV scrobbles file {string} with {int} scrobbles in January 2021")]
fn saved_csv_scrobbles(world: &mut CliWorld, filename: String, _count: usize) {
    write_csv_scrobbles(&world.work_dir.join(filename));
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
