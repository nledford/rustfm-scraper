use anyhow::Result;

use crate::application::ports::{Clock, MusicSource, Reporter, ScrobbleStore};
use crate::domain::{History, UserProfile, window};

/// Inputs for the fetch use case. `username` is already resolved by the CLI.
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

/// Fetches a user's recent tracks and merges them into saved history.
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
        reporter.fetching_profile(&request.username)?;
        let user = self.music_source.fetch_profile(&request.username).await?;
        reporter.profile(&user)?;

        let mut saved_tracks = History::default();
        if !request.new_file {
            match self.store.load(&user.name).await? {
                Some(history) => saved_tracks = history,
                None => {
                    reporter.existing_storage_missing(&user.name, self.store.kind())?;
                    self.store.ensure_ready(&user.name).await?;
                }
            }
        }

        let page = match request.page {
            Some(page) if page > 0 => page,
            _ => 1,
        };
        let limit = match request.limit {
            Some(limit) if limit > 0 => limit.min(1000),
            _ => 1000,
        };
        let from = request.from.unwrap_or(0);
        let to = request.to.unwrap_or_else(|| self.clock.now_unix());
        let min_timestamp = window::min_timestamp(
            request.current_day,
            self.clock.today_start_unix(),
            from,
            saved_tracks.most_recent().map(|track| track.timestamp_utc),
            0,
        );

        reporter.fetching_tracks()?;
        let new_scrobbles = self
            .music_source
            .fetch_recent_tracks(&user, page, limit, min_timestamp, to)
            .await?;
        if new_scrobbles.is_empty() {
            reporter.no_new_tracks()?;
            return Ok(FetchOutcome::NoNewTracks { user });
        }

        let new_tracks = new_scrobbles.len();
        let new_history = History::new(new_scrobbles);
        let total_saved = if saved_tracks.is_empty() {
            reporter.saving_tracks(new_tracks)?;
            self.store.save(&user.name, &new_history).await?
        } else {
            reporter.saving_new_tracks(new_tracks)?;
            self.store
                .append(&user.name, &mut saved_tracks, new_history.as_slice())
                .await?
        };

        reporter.saved(total_saved, user.play_count, request.current_day)?;
        Ok(FetchOutcome::Saved {
            user,
            new_tracks,
            total_saved,
        })
    }
}
