use std::io;

use crate::application::ports::StorageKind;
use crate::domain::{Stats, UserProfile};

/// User-facing progress and result output used by application use cases.
pub trait Reporter {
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
}
