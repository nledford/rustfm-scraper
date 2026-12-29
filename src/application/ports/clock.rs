/// Supplies current time to use cases without accessing the ambient clock.
pub trait Clock: Send + Sync {
    /// Current Unix timestamp in seconds.
    fn now_unix(&self) -> i64;

    /// Start of the current UTC day as a Unix timestamp in seconds.
    fn today_start_unix(&self) -> i64;
}
