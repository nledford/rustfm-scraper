use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;

/// Converts a Unix timestamp into the local calendar date for the supplied
/// time zone. The caller supplies the time zone so this function stays pure.
pub fn local_date(timestamp_utc: i64, time_zone: &TimeZone) -> Result<Date, jiff::Error> {
    let timestamp = Timestamp::from_second(timestamp_utc)?;
    Ok(timestamp.to_zoned_datetime(time_zone.clone()).date())
}
