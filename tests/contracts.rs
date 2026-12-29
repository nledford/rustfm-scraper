use rustfm_scraper::application::ports::{Calendar, Clock, CredentialStore};
use rustfm_scraper::infrastructure::calendar::SystemCalendar;
use rustfm_scraper::infrastructure::clock::SystemClock;
use rustfm_scraper::infrastructure::credentials::EnvCredentialStore;

#[test]
fn env_credential_store_reads_present_values_and_is_read_only() {
    let store = EnvCredentialStore::new();
    assert!(store.get("PATH").unwrap().is_some());
    assert_eq!(
        store.get("RUSTFM_DEFINITELY_UNSET_CREDENTIAL").unwrap(),
        None
    );
    assert!(store.set("RUSTFM_TEST_KEY", "value").is_err());
    assert!(store.delete("RUSTFM_TEST_KEY").is_err());
}

#[test]
fn system_clock_reports_consistent_utc_day_boundary() {
    let clock = SystemClock::new();
    let now = clock.now_unix();
    let today_start = clock.today_start_unix();
    assert!(now > 0);
    assert!(today_start <= now);
    assert_eq!(today_start.rem_euclid(86_400), 0);
    assert!(now - today_start < 86_400);
}

#[test]
fn system_calendar_exposes_configured_time_zone() {
    let calendar = SystemCalendar::with_time_zone(jiff::tz::TimeZone::UTC);
    assert_eq!(calendar.time_zone(), jiff::tz::TimeZone::UTC);
    let _ = SystemCalendar::new().time_zone();
}
