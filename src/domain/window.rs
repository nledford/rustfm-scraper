/// Determines the minimum timestamp for the next history fetch.
///
/// The precedence is: an explicit current-day request, then the newest saved
/// scrobble (with the existing nine-second overlap), then the database's
/// most-recent timestamp, then the explicit `from` value.
pub fn min_timestamp(
    current_day: bool,
    today_start_utc: i64,
    from: i64,
    saved_most_recent: Option<i64>,
    database_most_recent: i64,
) -> i64 {
    if current_day {
        today_start_utc
    } else if let Some(timestamp) = saved_most_recent {
        timestamp + 9
    } else if database_most_recent != 0 {
        database_most_recent
    } else {
        from
    }
}
