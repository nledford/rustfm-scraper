use jiff::tz::TimeZone;

/// Supplies the configured time zone for deriving local calendar dates.
pub trait Calendar: Send + Sync {
    fn time_zone(&self) -> TimeZone;
}
