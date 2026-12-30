use anyhow::Result;

use crate::application::ports::{
    AppendResult, Clock, FetchRunFinish, FetchRunStart, FetchStatus, MusicSource, Reporter,
    ScrobbleStore,
};
use crate::domain::{History, UserProfile, window};

/// Inputs for the fetch use case. `username` is resolved from the configured account.
pub struct FetchRequest {
    pub username: String,
    pub page: Option<i32>,
    pub limit: Option<i32>,
    pub from: Option<i64>,
    pub to: Option<i64>,
    pub new_file: bool,
    pub current_day: bool,
}

/// Structured result of a fetch.
#[derive(Debug, PartialEq, Eq)]
pub enum FetchOutcome {
    NoNewTracks {
        user: UserProfile,
    },
    Saved {
        user: UserProfile,
        new_tracks: usize,
        total_saved: i32,
    },
}

/// Fetches a user's recent tracks and merges them into the single account history.
pub struct FetchHistory<'a> {
    music_source: &'a dyn MusicSource,
    store: &'a dyn ScrobbleStore,
    clock: &'a dyn Clock,
}

impl<'a> FetchHistory<'a> {
    pub fn new(
        music_source: &'a dyn MusicSource,
        store: &'a dyn ScrobbleStore,
        clock: &'a dyn Clock,
    ) -> Self {
        Self {
            music_source,
            store,
            clock,
        }
    }

    pub async fn execute(
        &self,
        request: FetchRequest,
        reporter: &mut dyn Reporter,
    ) -> Result<FetchOutcome> {
        reporter.set_storage_kind(self.store.kind());
        reporter.fetching_profile(&request.username)?;
        let user = self.music_source.fetch_profile(&request.username).await?;
        reporter.profile(&user)?;

        let now = self.clock.now_unix();
        self.store.ensure_ready().await?;
        self.store.reconcile_profile(&user, now).await?;

        let saved_tracks = if request.new_file {
            History::default()
        } else {
            match self.store.load().await? {
                Some(history) => history,
                None => {
                    reporter.existing_storage_missing(&user.name, self.store.kind())?;
                    History::default()
                }
            }
        };

        let page = match request.page {
            Some(page) if page > 0 => page,
            _ => 1,
        };
        let limit = match request.limit {
            Some(limit) if limit > 0 => limit.min(200),
            _ => 50,
        };
        let from = request.from.unwrap_or(0);
        let to = request.to.unwrap_or(now);
        let min_timestamp = window::min_timestamp(
            request.current_day,
            self.clock.today_start_unix(),
            from,
            saved_tracks
                .most_recent()
                .map(|track| track.timestamp_utc()),
            0,
        );

        let run_id = self
            .store
            .begin_fetch_run(&FetchRunStart {
                source: "lastfm".into(),
                started_at: now,
                requested_from: Some(min_timestamp),
                requested_to: Some(to),
                page_size: Some(limit),
                expected_play_count: Some(user.play_count),
                app_version: Some(env!("CARGO_PKG_VERSION").to_string()),
            })
            .await?;

        let result = self
            .fetch_and_save(
                &user,
                page,
                limit,
                min_timestamp,
                to,
                now,
                &saved_tracks,
                run_id,
                request.new_file,
                request.current_day,
                reporter,
            )
            .await;

        match result {
            Ok((
                outcome,
                pages_fetched,
                reported_total,
                reported_total_pages,
                tracks_seen,
                added,
            )) => {
                self.store
                    .finish_fetch_run(
                        run_id,
                        &FetchRunFinish {
                            status: FetchStatus::Succeeded,
                            finished_at: self.clock.now_unix(),
                            pages_fetched,
                            reported_total,
                            reported_total_pages,
                            tracks_seen,
                            tracks_added: added,
                            error_code: None,
                        },
                    )
                    .await?;
                Ok(outcome)
            }
            Err(err) => {
                let _ = self
                    .store
                    .finish_fetch_run(
                        run_id,
                        &FetchRunFinish {
                            status: FetchStatus::Failed,
                            finished_at: self.clock.now_unix(),
                            pages_fetched: 0,
                            reported_total: None,
                            reported_total_pages: None,
                            tracks_seen: 0,
                            tracks_added: 0,
                            error_code: Some("fetch_failed".into()),
                        },
                    )
                    .await;
                Err(err)
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn fetch_and_save(
        &self,
        user: &UserProfile,
        page: i32,
        limit: i32,
        min_timestamp: i64,
        to: i64,
        fetched_at: i64,
        saved_tracks: &History,
        run_id: i64,
        is_replacement: bool,
        current_day: bool,
        reporter: &mut dyn Reporter,
    ) -> Result<(FetchOutcome, u32, Option<i64>, Option<i64>, usize, usize)> {
        reporter.fetching_tracks()?;
        let fetched = self
            .music_source
            .fetch_recent_tracks(user, page, limit, min_timestamp, to, fetched_at)
            .await?;
        let tracks_seen = fetched.scrobbles.len();
        if fetched.scrobbles.is_empty() {
            reporter.no_new_tracks()?;
            return Ok((
                FetchOutcome::NoNewTracks { user: user.clone() },
                fetched.pages_fetched,
                fetched.reported_total,
                fetched.reported_total_pages,
                0,
                0,
            ));
        }

        let new_history = History::new(fetched.scrobbles);
        let new_tracks = new_history.len();
        let append_result = if saved_tracks.is_empty() && !is_replacement {
            reporter.saving_tracks(new_tracks)?;
            self.store
                .append(new_history.as_slice(), Some(run_id))
                .await?
        } else if saved_tracks.is_empty() {
            reporter.saving_tracks(new_tracks)?;
            let total = self.store.save(&new_history, Some(run_id)).await?;
            AppendResult {
                added: new_tracks,
                total,
            }
        } else {
            reporter.saving_new_tracks(new_tracks)?;
            self.store
                .append(new_history.as_slice(), Some(run_id))
                .await?
        };

        reporter.saved(append_result.total, user.play_count, current_day)?;
        Ok((
            FetchOutcome::Saved {
                user: user.clone(),
                new_tracks,
                total_saved: append_result.total,
            },
            fetched.pages_fetched,
            fetched.reported_total,
            fetched.reported_total_pages,
            tracks_seen,
            append_result.added,
        ))
    }
}
