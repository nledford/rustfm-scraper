use num_format::{Locale, SystemLocale};

pub fn get_locale() -> Locale {
    let system_locale = SystemLocale::default()
        .expect("Error retrieving system locale")
        .name()[..2]
        .trim()
        .to_lowercase();

    // If the system locale cannot be used, default to American English locale
    Locale::from_name(system_locale).unwrap_or(Locale::en)
}

/// Retrieves the current UTC date and time as a unix timestamp in seconds
pub fn get_current_unix_timestamp() -> i64 {
    jiff::Timestamp::now().as_second()
}

/// Retrieves the start of the current UTC day as a unix timestamp in seconds
pub fn get_current_day_start_unix_timestamp() -> i64 {
    get_current_unix_timestamp().div_euclid(86_400) * 86_400
}
