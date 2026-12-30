use std::io;

use crate::application::ports::StorageKind;
use crate::domain::{Stats, UserProfile};

/// User-facing progress and result output used by application use cases.
pub trait Reporter {
    fn set_storage_kind(&mut self, _kind: StorageKind) {}
    fn fetching_profile(&mut self, username: &str) -> io::Result<()>;
    fn profile(&mut self, user: &UserProfile) -> io::Result<()>;
    fn existing_storage_missing(&mut self, username: &str, kind: StorageKind) -> io::Result<()>;
    fn fetching_tracks(&mut self) -> io::Result<()>;
    fn no_new_tracks(&mut self) -> io::Result<()>;
    fn saving_new_tracks(&mut self, count: usize) -> io::Result<()>;
    fn saving_tracks(&mut self, count: usize) -> io::Result<()>;
    fn saved(&mut self, total: i32, expected: i32, current_day: bool) -> io::Result<()>;
    fn no_saved_file(&mut self, username: &str) -> io::Result<()>;
    fn crunching_stats(&mut self, username: &str) -> io::Result<()>;
    fn stats(&mut self, stats: &Stats) -> io::Result<()>;
    fn export_started(&mut self, _destination: &str, _dry_run: bool) -> io::Result<()> {
        Ok(())
    }
    fn export_progress(
        &mut self,
        _destination: &str,
        _sent: usize,
        _failed: usize,
    ) -> io::Result<()> {
        Ok(())
    }
    #[allow(clippy::too_many_arguments)]
    fn export_finished(
        &mut self,
        _destination: &str,
        _seen: usize,
        _planned: usize,
        _sent: usize,
        _skipped: usize,
        _failed: usize,
        _dry_run: bool,
    ) -> io::Result<()> {
        Ok(())
    }
}
