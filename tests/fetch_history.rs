use std::collections::VecDeque;
use std::io;
use std::sync::Mutex;

use anyhow::Result;
use async_trait::async_trait;
use jiff::tz::TimeZone;

use rustfm_scraper::application::ports::{
    AccountMismatch, AppendResult, Calendar, Clock, FetchRunFinish, FetchRunStart, FetchStatus,
    FetchedTracks, MusicSource, Reporter, ScrobbleStore, StorageKind,
};
use rustfm_scraper::application::{CalculateStats, FetchHistory, FetchOutcome, FetchRequest};
use rustfm_scraper::domain::{History, Scrobble, ScrobbleSeed, Stats, UserProfile};

type FetchCall = (i32, i32, i64, i64, i64);

struct FakeMusicSource {
    profile: UserProfile,
    tracks: Mutex<VecDeque<Vec<Scrobble>>>,
    calls: Mutex<Vec<FetchCall>>,
    profile_error: bool,
    tracks_error: bool,
}

impl FakeMusicSource {
    fn new(profile: UserProfile, tracks: Vec<Vec<Scrobble>>) -> Self {
        Self {
            profile,
            tracks: Mutex::new(tracks.into()),
            calls: Mutex::new(Vec::new()),
            profile_error: false,
            tracks_error: false,
        }
    }

    fn failing_profile(mut self) -> Self {
        self.profile_error = true;
        self
    }

    fn failing_tracks(mut self) -> Self {
        self.tracks_error = true;
        self
    }
}

#[async_trait]
impl MusicSource for FakeMusicSource {
    async fn fetch_profile(&self, _username: &str) -> Result<UserProfile> {
        if self.profile_error {
            anyhow::bail!("profile failed");
        }
        Ok(self.profile.clone())
    }

    async fn fetch_recent_tracks(
        &self,
        _user: &UserProfile,
        page: i32,
        limit: i32,
        from: i64,
        to: i64,
        fetched_at_utc: i64,
    ) -> Result<FetchedTracks> {
        self.calls
            .lock()
            .unwrap()
            .push((page, limit, from, to, fetched_at_utc));
        if self.tracks_error {
            anyhow::bail!("tracks failed");
        }
        let scrobbles = self.tracks.lock().unwrap().pop_front().unwrap_or_default();
        let reported_total = scrobbles.len() as i64;
        Ok(FetchedTracks {
            scrobbles,
            pages_fetched: 1,
            reported_total: Some(reported_total),
            reported_total_pages: Some(1),
        })
    }
}

struct FakeStore {
    history: Mutex<Option<History>>,
    save_calls: Mutex<usize>,
    append_calls: Mutex<usize>,
    fetch_ids: Mutex<Vec<Option<i64>>>,
    reconciled: Mutex<Vec<(UserProfile, i64)>>,
    next_run_id: Mutex<i64>,
    started_runs: Mutex<Vec<(i64, FetchRunStart)>>,
    finished_runs: Mutex<Vec<(i64, FetchRunFinish)>>,
    account_mismatch: bool,
    fail_reconcile: bool,
    fail_load: bool,
    fail_begin_run: bool,
    fail_append: bool,
    fail_save: bool,
    fail_finish_run: bool,
}

impl FakeStore {
    fn new(history: Option<History>) -> Self {
        Self {
            history: Mutex::new(history),
            save_calls: Mutex::new(0),
            append_calls: Mutex::new(0),
            fetch_ids: Mutex::new(Vec::new()),
            reconciled: Mutex::new(Vec::new()),
            next_run_id: Mutex::new(0),
            started_runs: Mutex::new(Vec::new()),
            finished_runs: Mutex::new(Vec::new()),
            account_mismatch: false,
            fail_reconcile: false,
            fail_load: false,
            fail_begin_run: false,
            fail_append: false,
            fail_save: false,
            fail_finish_run: false,
        }
    }

    fn account_mismatch(mut self) -> Self {
        self.account_mismatch = true;
        self
    }

    fn failing_append(mut self) -> Self {
        self.fail_append = true;
        self
    }

    fn failing_reconcile(mut self) -> Self {
        self.fail_reconcile = true;
        self
    }

    fn failing_begin_run(mut self) -> Self {
        self.fail_begin_run = true;
        self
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

    async fn ensure_ready(&self) -> Result<()> {
        Ok(())
    }

    async fn reconcile_profile(&self, profile: &UserProfile, observed_at: i64) -> Result<()> {
        if self.account_mismatch {
            return Err(AccountMismatch {
                stored: Some("other-id".into()),
                fetched: profile.lastfm_id.clone(),
            }
            .into());
        }
        if self.fail_reconcile {
            anyhow::bail!("reconcile failed");
        }
        self.reconciled
            .lock()
            .unwrap()
            .push((profile.clone(), observed_at));
        Ok(())
    }

    async fn load(&self) -> Result<Option<History>> {
        if self.fail_load {
            anyhow::bail!("load failed");
        }
        Ok(self.history())
    }

    async fn save(&self, history: &History, fetch_id: Option<i64>) -> Result<i32> {
        *self.save_calls.lock().unwrap() += 1;
        self.fetch_ids.lock().unwrap().push(fetch_id);
        if self.fail_save {
            anyhow::bail!("save failed");
        }
        *self.history.lock().unwrap() = Some(history.clone());
        Ok(history.total_saved_scrobbles())
    }

    async fn append(
        &self,
        new_scrobbles: &[Scrobble],
        fetch_id: Option<i64>,
    ) -> Result<AppendResult> {
        *self.append_calls.lock().unwrap() += 1;
        self.fetch_ids.lock().unwrap().push(fetch_id);
        if self.fail_append {
            anyhow::bail!("append failed");
        }
        let mut guard = self.history.lock().unwrap();
        let mut current = guard.take().unwrap_or_default();
        let before = current.len();
        current.append(new_scrobbles.iter().cloned());
        let added = current.len().saturating_sub(before);
        let total = current.total_saved_scrobbles();
        *guard = Some(current);
        Ok(AppendResult { added, total })
    }

    async fn most_recent(&self) -> Result<Option<i64>> {
        Ok(self
            .history()
            .and_then(|history| history.most_recent().map(|s| s.timestamp_utc())))
    }

    async fn begin_fetch_run(&self, start: &FetchRunStart) -> Result<i64> {
        if self.fail_begin_run {
            anyhow::bail!("begin run failed");
        }
        let mut id = self.next_run_id.lock().unwrap();
        *id += 1;
        let run_id = *id;
        self.started_runs
            .lock()
            .unwrap()
            .push((run_id, start.clone()));
        Ok(run_id)
    }

    async fn finish_fetch_run(&self, run_id: i64, finish: &FetchRunFinish) -> Result<()> {
        self.finished_runs
            .lock()
            .unwrap()
            .push((run_id, finish.clone()));
        if self.fail_finish_run {
            anyhow::bail!("finish run failed");
        }
        Ok(())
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

struct FixedCalendar;

impl Calendar for FixedCalendar {
    fn time_zone(&self) -> TimeZone {
        TimeZone::UTC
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
        lastfm_id: Some("tester-id".into()),
        name: "tester".into(),
        play_count: 3,
        profile_url: Some("https://example.invalid/tester".into()),
        registered_at: Some(1),
    }
}

fn scrobble(timestamp_utc: i64, title: &str) -> Scrobble {
    let fetched_at_utc = timestamp_utc.max(1);
    Scrobble::new(ScrobbleSeed {
        title: title.into(),
        artist: "Artist".into(),
        album: Some("Album".into()),
        track_mbid: None,
        artist_mbid: None,
        album_mbid: None,
        track_url: None,
        artist_url: None,
        album_url: None,
        loved: Some(false),
        loved_observed_at: Some(fetched_at_utc),
        timestamp_utc,
        source: "lastfm".into(),
        fetched_at_utc,
    })
    .unwrap()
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
        &[(1, 50, 1_009, 5_000, 5_000)]
    );
    assert_eq!(*store.append_calls.lock().unwrap(), 1);
    assert_eq!(*store.save_calls.lock().unwrap(), 0);
    assert_eq!(store.history().unwrap().len(), 3);
    assert!(reporter.events.contains(&"saving_new:2".into()));
    assert!(reporter.events.contains(&"saved:3:3:false".into()));

    let reconciled = store.reconciled.lock().unwrap();
    assert_eq!(reconciled.as_slice(), &[(user(), 5_000)]);

    let started = store.started_runs.lock().unwrap();
    assert_eq!(started.len(), 1);
    let (run_id, start) = &started[0];
    assert_eq!(*run_id, 1);
    assert_eq!(start.source, "lastfm");
    assert_eq!(start.started_at, 5_000);
    assert_eq!(start.requested_from, Some(1_009));
    assert_eq!(start.requested_to, Some(5_000));
    assert_eq!(start.page_size, Some(50));
    assert_eq!(start.expected_play_count, Some(3));

    let finished = store.finished_runs.lock().unwrap();
    assert_eq!(finished.len(), 1);
    assert_eq!(finished[0].0, 1);
    let finish = &finished[0].1;
    assert_eq!(finish.status, FetchStatus::Succeeded);
    assert_eq!(finish.finished_at, 5_000);
    assert_eq!(finish.pages_fetched, 1);
    assert_eq!(finish.reported_total, Some(2));
    assert_eq!(finish.reported_total_pages, Some(1));
    assert_eq!(finish.tracks_seen, 2);
    assert_eq!(finish.tracks_added, 2);
    assert_eq!(finish.error_code, None);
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
        &[(1, 50, 4_000, 5_000, 5_000)]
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

    let finished = store.finished_runs.lock().unwrap();
    assert_eq!(finished.len(), 1);
    assert_eq!(finished[0].1.status, FetchStatus::Succeeded);
    assert_eq!(finished[0].1.tracks_seen, 0);
    assert_eq!(finished[0].1.tracks_added, 0);
}

#[tokio::test]
async fn first_fetch_appends_with_fetch_provenance_instead_of_destructive_save() {
    let source = FakeMusicSource::new(user(), vec![vec![scrobble(2_000, "Fresh")]]);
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

    assert_eq!(
        outcome,
        FetchOutcome::Saved {
            user: user(),
            new_tracks: 1,
            total_saved: 1,
        }
    );
    assert_eq!(*store.save_calls.lock().unwrap(), 0);
    assert_eq!(*store.append_calls.lock().unwrap(), 1);
    assert!(reporter.events.contains(&"saving:1".into()));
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
    assert_eq!(store.history().unwrap().as_slice()[0].title(), "Fresh");
}

#[tokio::test]
async fn calculate_stats_returns_value_or_missing_result() {
    let store = FakeStore::new(Some(History::new(vec![
        scrobble(1_609_502_400, "A"),
        scrobble(1_610_280_000, "B"),
    ])));
    let mut reporter = RecordingReporter::default();
    let calendar = FixedCalendar;

    let stats = CalculateStats::new(&store, &calendar)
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
        CalculateStats::new(&empty_store, &calendar)
            .execute("tester", &mut reporter)
            .await
            .unwrap()
            .is_none()
    );
    assert!(reporter.events.contains(&"no_file:tester".into()));
}

#[tokio::test]
async fn fetch_enforces_documented_limit_default_and_maximum() {
    for (limit, expected) in [
        (None, 50),
        (Some(0), 50),
        (Some(-10), 50),
        (Some(200), 200),
        (Some(201), 200),
        (Some(1), 1),
    ] {
        let source = FakeMusicSource::new(user(), vec![Vec::new()]);
        let store = FakeStore::new(None);
        let clock = FakeClock {
            now: 5_000,
            today_start: 4_000,
        };
        let mut reporter = RecordingReporter::default();
        let mut req = request("default");
        req.limit = limit;

        FetchHistory::new(&source, &store, &clock)
            .execute(req, &mut reporter)
            .await
            .unwrap();

        let calls = source.calls.lock().unwrap();
        assert_eq!(calls[0].1, expected, "limit input {limit:?}");
    }
}

#[tokio::test]
async fn fetch_profile_failure_propagates_without_starting_a_run() {
    let source = FakeMusicSource::new(user(), Vec::new()).failing_profile();
    let store = FakeStore::new(None);
    let clock = FakeClock {
        now: 5_000,
        today_start: 4_000,
    };
    let mut reporter = RecordingReporter::default();

    let error = FetchHistory::new(&source, &store, &clock)
        .execute(request("default"), &mut reporter)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("profile failed"));
    assert!(store.started_runs.lock().unwrap().is_empty());
    assert!(store.finished_runs.lock().unwrap().is_empty());
}

#[tokio::test]
async fn fetch_account_mismatch_refuses_tracks_and_writes() {
    let source = FakeMusicSource::new(user(), vec![vec![scrobble(2_000, "Track")]]);
    let store = FakeStore::new(Some(History::new(vec![scrobble(1_000, "Old")]))).account_mismatch();
    let clock = FakeClock {
        now: 5_000,
        today_start: 4_000,
    };
    let mut reporter = RecordingReporter::default();

    let error = FetchHistory::new(&source, &store, &clock)
        .execute(request("default"), &mut reporter)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("account mismatch"));
    assert!(source.calls.lock().unwrap().is_empty());
    assert!(store.started_runs.lock().unwrap().is_empty());
    assert_eq!(*store.append_calls.lock().unwrap(), 0);
    assert_eq!(*store.save_calls.lock().unwrap(), 0);
    assert_eq!(store.history().unwrap().len(), 1);
}

#[tokio::test]
async fn fetch_tracks_failure_records_failed_run() {
    let source = FakeMusicSource::new(user(), Vec::new()).failing_tracks();
    let store = FakeStore::new(None);
    let clock = FakeClock {
        now: 5_000,
        today_start: 4_000,
    };
    let mut reporter = RecordingReporter::default();

    let error = FetchHistory::new(&source, &store, &clock)
        .execute(request("default"), &mut reporter)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("tracks failed"));
    assert_eq!(store.started_runs.lock().unwrap().len(), 1);
    let finished = store.finished_runs.lock().unwrap();
    assert_eq!(finished.len(), 1);
    assert_eq!(finished[0].1.status, FetchStatus::Failed);
    assert_eq!(finished[0].1.error_code.as_deref(), Some("fetch_failed"));
}

#[tokio::test]
async fn fetch_append_failure_records_failed_run() {
    let source = FakeMusicSource::new(user(), vec![vec![scrobble(2_000, "New")]]);
    let store = FakeStore::new(None).failing_append();
    let clock = FakeClock {
        now: 5_000,
        today_start: 4_000,
    };
    let mut reporter = RecordingReporter::default();

    let error = FetchHistory::new(&source, &store, &clock)
        .execute(request("default"), &mut reporter)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("append failed"));
    assert_eq!(
        store.finished_runs.lock().unwrap()[0].1.status,
        FetchStatus::Failed
    );
    assert_eq!(
        store.finished_runs.lock().unwrap()[0]
            .1
            .error_code
            .as_deref(),
        Some("fetch_failed")
    );
}

#[tokio::test]
async fn fetch_links_scrobbles_to_run_and_supports_replacement_save() {
    let source = FakeMusicSource::new(user(), vec![vec![scrobble(2_000, "New")]]);
    let store = FakeStore::new(None);
    let clock = FakeClock {
        now: 5_000,
        today_start: 4_000,
    };
    let mut reporter = RecordingReporter::default();
    FetchHistory::new(&source, &store, &clock)
        .execute(request("default"), &mut reporter)
        .await
        .unwrap();
    assert_eq!(*store.fetch_ids.lock().unwrap(), vec![Some(1)]);

    let source = FakeMusicSource::new(user(), vec![vec![scrobble(3_000, "Replacement")]]);
    let mut req = request("default");
    req.new_file = true;
    FetchHistory::new(&source, &store, &clock)
        .execute(req, &mut reporter)
        .await
        .unwrap();
    assert_eq!(*store.fetch_ids.lock().unwrap(), vec![Some(1), Some(2)]);
}

#[tokio::test]
async fn fetch_reconcile_failure_stops_before_starting_run() {
    let source = FakeMusicSource::new(user(), vec![vec![scrobble(2_000, "New")]]);
    let store = FakeStore::new(None).failing_reconcile();
    let clock = FakeClock {
        now: 5_000,
        today_start: 4_000,
    };
    let mut reporter = RecordingReporter::default();

    let error = FetchHistory::new(&source, &store, &clock)
        .execute(request("default"), &mut reporter)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("reconcile failed"));
    assert!(store.started_runs.lock().unwrap().is_empty());
    assert!(source.calls.lock().unwrap().is_empty());
}

#[tokio::test]
async fn fetch_begin_run_failure_stops_before_fetching_tracks() {
    let source = FakeMusicSource::new(user(), vec![vec![scrobble(2_000, "New")]]);
    let store = FakeStore::new(None).failing_begin_run();
    let clock = FakeClock {
        now: 5_000,
        today_start: 4_000,
    };
    let mut reporter = RecordingReporter::default();

    let error = FetchHistory::new(&source, &store, &clock)
        .execute(request("default"), &mut reporter)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("begin run failed"));
    assert!(source.calls.lock().unwrap().is_empty());
    assert!(store.finished_runs.lock().unwrap().is_empty());
}
