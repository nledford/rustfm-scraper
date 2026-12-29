use anyhow::Result;

use crate::application::ports::{Reporter, ScrobbleStore};
use crate::domain::Stats;

/// Loads saved scrobbles and returns their derived statistics.
pub struct CalculateStats<'a> {
    store: &'a dyn ScrobbleStore,
}

impl<'a> CalculateStats<'a> {
    pub fn new(store: &'a dyn ScrobbleStore) -> Self {
        Self { store }
    }

    pub async fn execute(
        &self,
        username: &str,
        reporter: &mut dyn Reporter,
    ) -> Result<Option<Stats>> {
        let Some(history) = self.store.load(username).await? else {
            reporter.no_saved_file(username)?;
            return Ok(None);
        };

        reporter.crunching_stats(username)?;
        let stats = history.generate_stats();
        reporter.stats(&stats)?;
        Ok(Some(stats))
    }
}
