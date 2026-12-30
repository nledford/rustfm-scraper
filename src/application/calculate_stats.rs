use anyhow::Result;

use crate::application::ports::{Calendar, Reporter, ScrobbleStore};
use crate::domain::Stats;

/// Loads saved scrobbles and returns their derived statistics.
pub struct CalculateStats<'a> {
    store: &'a dyn ScrobbleStore,
    calendar: &'a dyn Calendar,
}

impl<'a> CalculateStats<'a> {
    pub fn new(store: &'a dyn ScrobbleStore, calendar: &'a dyn Calendar) -> Self {
        Self { store, calendar }
    }

    pub async fn execute(
        &self,
        display_name: &str,
        reporter: &mut dyn Reporter,
    ) -> Result<Option<Stats>> {
        reporter.set_storage_kind(self.store.kind());
        let Some(history) = self.store.load().await? else {
            reporter.no_saved_file(display_name)?;
            return Ok(None);
        };

        reporter.crunching_stats(display_name)?;
        let stats = history.generate_stats(&self.calendar.time_zone())?;
        reporter.stats(&stats)?;
        Ok(Some(stats))
    }
}
