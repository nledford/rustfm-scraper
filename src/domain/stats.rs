use std::collections::HashMap;

use jiff::civil::Date;

use crate::domain::Scrobble;

pub struct Stats {
    pub average_tracks_per_day: f64,
    pub average_tracks_per_week: f64,
    pub average_tracks_per_month: f64,
    pub average_tracks_per_year: f64,
    pub best_month: (String, i32),
}

impl Stats {
    pub fn new(scrobbles: &[Scrobble]) -> Self {
        Self {
            average_tracks_per_day: calculate_daily_average(scrobbles),
            average_tracks_per_week: calculate_weekly_average(scrobbles),
            average_tracks_per_month: calculate_monthly_average(scrobbles),
            average_tracks_per_year: calculate_yearly_average(scrobbles),
            best_month: calculate_best_month(scrobbles),
        }
    }
}

fn calculate_daily_average(scrobbles: &[Scrobble]) -> f64 {
    let mut groups: HashMap<Date, i32> = HashMap::new();

    for scrobble in scrobbles {
        *groups.entry(scrobble.date()).or_insert(0) += 1;
    }

    groups.values().sum::<i32>() as f64 / get_total_days(scrobbles) as f64
}

fn calculate_weekly_average(scrobbles: &[Scrobble]) -> f64 {
    let mut groups: HashMap<i8, i32> = HashMap::new();

    for scrobble in scrobbles {
        *groups
            .entry(scrobble.date().iso_week_date().week())
            .or_insert(0) += 1;
    }

    groups.values().sum::<i32>() as f64 / get_total_weeks(scrobbles)
}

fn calculate_monthly_average(scrobbles: &[Scrobble]) -> f64 {
    let mut groups: HashMap<i8, i32> = HashMap::new();

    for scrobble in scrobbles {
        *groups.entry(scrobble.date().month()).or_insert(0) += 1;
    }

    groups.values().sum::<i32>() as f64 / get_total_months(scrobbles)
}

fn calculate_yearly_average(scrobbles: &[Scrobble]) -> f64 {
    let mut groups: HashMap<i16, i32> = HashMap::new();

    for scrobble in scrobbles {
        *groups.entry(scrobble.date().year()).or_insert(0) += 1;
    }

    groups.values().sum::<i32>() as f64 / get_total_years(scrobbles)
}

fn calculate_best_month(scrobbles: &[Scrobble]) -> (String, i32) {
    let mut groups: HashMap<String, i32> = HashMap::new();

    for scrobble in scrobbles {
        *groups.entry(scrobble.month_year()).or_insert(0) += 1;
    }

    let best_month = groups
        .iter()
        .max_by_key(|(_, count)| *count)
        .expect("Error retrieving best month");

    (best_month.0.to_string(), *best_month.1)
}

fn get_total_days(scrobbles: &[Scrobble]) -> i64 {
    let first_date = scrobbles.last().expect("Could not get first track").date();
    let last_date = scrobbles.first().expect("Could not get last track").date();

    (last_date.duration_since(first_date).as_secs() / 86_400).max(1)
}

fn get_total_weeks(scrobbles: &[Scrobble]) -> f64 {
    get_total_days(scrobbles) as f64 / (365 / 52) as f64
}

fn get_total_months(scrobbles: &[Scrobble]) -> f64 {
    get_total_days(scrobbles) as f64 / (365 / 12) as f64
}

fn get_total_years(scrobbles: &[Scrobble]) -> f64 {
    get_total_days(scrobbles) as f64 / 365_f64
}
