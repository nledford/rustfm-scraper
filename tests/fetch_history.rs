use std::collections::VecDeque;
use std::io;
use std::sync::Mutex;

use anyhow::Result;
use async_trait::async_trait;

use rustfm_scraper::application::ports::{
    Clock, MusicSource, Reporter, ScrobbleStore, StorageKind,
};
use rustfm_scraper::application::{CalculateStats, FetchHistory, FetchOutcome, FetchRequest};
use rustfm_scraper::domain::{History, Scrobble, Stats, UserProfile};

struct FakeMusicSource {
    profile: UserProfile,
    tracks: Mutex<VecDeque<Vec<Scrobble>>>,
    calls: Mutex<Vec<(i32, i32, i64, i64)>>,
}

impl FakeMusicSource {
    fn new(profile: UserProfile, tracks: Vec<Vec<Scrobble>>) -> Self {
        Self {
            profile,
            tracks: Mutex::new(tracks.into()),
            calls: Mutex::new(Vec::new()),
        }
    }
}

#[async_trait]
impl MusicSource for FakeMusicSource {
    async fn fetch_profile(&self, _username: &str) -> Result<UserProfile> {
        Ok(self.profile.clone())
    }

    async fn fetch_recent_tracks(
        &self,
        _user: &UserProfile,
        page: i32,
        limit: i32,
        from: i64,
        to: i64,
    ) -> Result<Vec<Scrobble>> {
        self.calls.lock().unwrap().push((page, limit, from, to));
        Ok(self.tracks.lock().unwrap().pop_front().unwrap_or_default())
    }
}

struct FakeStore {
    history: Mutex<Option<History>>,
    save_calls: Mutex<usize>,
    append_calls: Mutex<usize>,
}

impl FakeStore {
    fn new(history: Option<History>) -> Self {
        Self {
            history: Mutex::new(history),
            save_calls: Mutex::new(0),
            append_calls: Mutex::new(0),
        }
    }

    fn history(&self) -> Option<History> {
        self.history.lock().unwrap().clone()
    }
}

#[async_trait(?Send)]
impl ScrobbleStore for FakeStore {
    fn kind(&self) -> StorageKind {
        StorageKind::File
    }

    async fn ensure_ready(&self, _username: &str) -> Result<()> {
        Ok(())
    }

    async fn load(&self, _username: &str) -> Result<Option<History>> {
        Ok(self.history())
    }

    async fn save(&self, _username: &str, history: &History) -> Result<i32> {
        *self.save_calls.lock().unwrap() += 1;
        *self.history.lock().unwrap() = Some(history.clone());
        Ok(history.total_saved_scrobbles())
    }

    async fn append(
        &self,
        _username: &str,
        history: &mut History,
        new_scrobbles: &[Scrobble],
    ) -> Result<i32> {
        *self.append_calls.lock().unwrap() += 1;
        history.append(new_scrobbles.iter().cloned());
        *self.history.lock().unwrap() = Some(history.clone());
        Ok(history.total_saved_scrobbles())
    }

    async fn most_recent(&self, _username: &str) -> Result<Option<i64>> {
        Ok(self
            .history()
            .and_then(|history| history.most_recent().map(|s| s.timestamp_utc)))
    }
}

struct FakeClock {
    now: i64,
    today_start: i64,
}

impl Clock for FakeClock {
    fn now_unix(&self) -> i64 {
        self.now
    }

    fn today_start_unix(&self) -> i64 {
        self.today_start
    }
}

#[derive(Default)]
struct RecordingReporter {
    events: Vec<String>,
}

impl Reporter for RecordingReporter {
    fn fetching_profile(&mut self, username: &str) -> io::Result<()> {
        self.events.push(format!("fetching_profile:{username}"));
        Ok(())
    }

    fn profile(&mut self, user: &UserProfile) -> io::Result<()> {
        self.events.push(format!("profile:{}", user.name));
        Ok(())
    }

    fn existing_storage_missing(&mut self, username: &str, kind: StorageKind) -> io::Result<()> {
        self.events.push(format!("missing:{username}:{kind:?}"));
        Ok(())
    }

    fn fetching_tracks(&mut self) -> io::Result<()> {
        self.events.push("fetching_tracks".into());
        Ok(())
    }

    fn no_new_tracks(&mut self) -> io::Result<()> {
        self.events.push("no_new_tracks".into());
        Ok(())
    }

    fn saving_new_tracks(&mut self, count: usize) -> io::Result<()> {
        self.events.push(format!("saving_new:{count}"));
        Ok(())
    }

    fn saving_tracks(&mut self, count: usize) -> io::Result<()> {
        self.events.push(format!("saving:{count}"));
        Ok(())
    }

    fn saved(&mut self, total: i32, expected: i32, current_day: bool) -> io::Result<()> {
        self.events
            .push(format!("saved:{total}:{expected}:{current_day}"));
        Ok(())
    }

    fn no_saved_file(&mut self, username: &str) -> io::Result<()> {
        self.events.push(format!("no_file:{username}"));
        Ok(())
    }

    fn crunching_stats(&mut self, username: &str) -> io::Result<()> {
        self.events.push(format!("crunching:{username}"));
        Ok(())
    }

    fn stats(&mut self, stats: &Stats) -> io::Result<()> {
        self.events.push(format!("stats:{}", stats.best_month.0));
        Ok(())
    }
}

fn user() -> UserProfile {
    UserProfile {
        name: "tester".into(),
        play_count: 3,
    }
}

fn scrobble(timestamp_utc: i64, title: &str) -> Scrobble {
    Scrobble {
        title: title.into(),
        artist: "Artist".into(),
        album: "Album".into(),
        loved: false,
        timestamp_utc,
        local_date: jiff::civil::date(2021, 1, 1),
        mbid: None,
    }
}

fn request(username: &str) -> FetchRequest {
    FetchRequest {
        username: username.into(),
        page: None,
        limit: None,
        from: None,
        to: None,
        new_file: false,
        current_day: false,
    }
}

#[tokio::test]
async fn fetch_uses_saved_scrobble_window_and_appends() {
    let saved = History::new(vec![scrobble(1_000, "Old")]);
    let source = FakeMusicSource::new(
        user(),
        vec![vec![scrobble(1_010, "New A"), scrobble(1_020, "New B")]],
    );
    let store = FakeStore::new(Some(saved));
    let clock = FakeClock {
        now: 5_000,
        today_start: 4_000,
    };
    let mut reporter = RecordingReporter::default();

    let outcome = FetchHistory::new(&source, &store, &clock)
        .execute(request("default"), &mut reporter)
        .await
        .unwrap();

    assert_eq!(
        outcome,
        FetchOutcome::Saved {
            user: user(),
            new_tracks: 2,
            total_saved: 3,
        }
    );
    assert_eq!(
        source.calls.lock().unwrap().as_slice(),
        &[(1, 1000, 1_009, 5_000)]
    );
    assert_eq!(*store.append_calls.lock().unwrap(), 1);
    assert_eq!(*store.save_calls.lock().unwrap(), 0);
    assert_eq!(store.history().unwrap().len(), 3);
    assert!(reporter.events.contains(&"saving_new:2".into()));
    assert!(reporter.events.contains(&"saved:3:3:false".into()));
}

#[tokio::test]
async fn fetch_current_day_uses_clock_day_start() {
    let source = FakeMusicSource::new(user(), vec![vec![scrobble(4_500, "Today")]]);
    let store = FakeStore::new(Some(History::new(vec![scrobble(1_000, "Old")])));
    let clock = FakeClock {
        now: 5_000,
        today_start: 4_000,
    };
    let mut reporter = RecordingReporter::default();
    let mut req = request("default");
    req.current_day = true;

    FetchHistory::new(&source, &store, &clock)
        .execute(req, &mut reporter)
        .await
        .unwrap();

    assert_eq!(
        source.calls.lock().unwrap().as_slice(),
        &[(1, 1000, 4_000, 5_000)]
    );
    assert!(reporter.events.contains(&"saved:2:3:true".into()));
}

#[tokio::test]
async fn fetch_no_new_tracks_does_not_write() {
    let source = FakeMusicSource::new(user(), vec![Vec::new()]);
    let store = FakeStore::new(None);
    let clock = FakeClock {
        now: 5_000,
        today_start: 4_000,
    };
    let mut reporter = RecordingReporter::default();

    let outcome = FetchHistory::new(&source, &store, &clock)
        .execute(request("default"), &mut reporter)
        .await
        .unwrap();

    assert_eq!(outcome, FetchOutcome::NoNewTracks { user: user() });
    assert_eq!(*store.save_calls.lock().unwrap(), 0);
    assert_eq!(*store.append_calls.lock().unwrap(), 0);
    assert!(reporter.events.contains(&"no_new_tracks".into()));
    assert!(reporter.events.contains(&"missing:tester:File".into()));
}

#[tokio::test]
async fn fetch_new_file_replaces_existing_history() {
    let source = FakeMusicSource::new(user(), vec![vec![scrobble(2_000, "Fresh")]]);
    let store = FakeStore::new(Some(History::new(vec![scrobble(1_000, "Old")])));
    let clock = FakeClock {
        now: 5_000,
        today_start: 4_000,
    };
    let mut reporter = RecordingReporter::default();
    let mut req = request("default");
    req.new_file = true;

    let outcome = FetchHistory::new(&source, &store, &clock)
        .execute(req, &mut reporter)
        .await
        .unwrap();

    assert_eq!(
        outcome,
        FetchOutcome::Saved {
            user: user(),
            new_tracks: 1,
            total_saved: 1,
        }
    );
    assert_eq!(*store.save_calls.lock().unwrap(), 1);
    assert_eq!(*store.append_calls.lock().unwrap(), 0);
    assert_eq!(store.history().unwrap().as_slice()[0].title, "Fresh");
}

#[tokio::test]
async fn calculate_stats_returns_value_or_missing_result() {
    let store = FakeStore::new(Some(History::new(vec![
        scrobble(1_609_502_400, "A"),
        scrobble(1_610_280_000, "B"),
    ])));
    let mut reporter = RecordingReporter::default();

    let stats = CalculateStats::new(&store)
        .execute("tester", &mut reporter)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stats.best_month, ("January-2021".into(), 2));
    assert!(reporter.events.contains(&"crunching:tester".into()));
    assert!(reporter.events.contains(&"stats:January-2021".into()));

    let empty_store = FakeStore::new(None);
    let mut reporter = RecordingReporter::default();
    assert!(
        CalculateStats::new(&empty_store)
            .execute("tester", &mut reporter)
            .await
            .unwrap()
            .is_none()
    );
    assert!(reporter.events.contains(&"no_file:tester".into()));
}
