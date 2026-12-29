use std::collections::HashMap;

use jiff::civil::Date;
use jiff::tz::TimeZone;

use crate::domain::error::DomainError;
use crate::domain::time;

#[derive(Clone, Debug, PartialEq)]
pub struct Stats {
    pub average_tracks_per_day: f64,
    pub average_tracks_per_week: f64,
    pub average_tracks_per_month: f64,
    pub average_tracks_per_year: f64,
    pub best_month: (String, i32),
}

impl Default for Stats {
    fn default() -> Self {
        Self {
            average_tracks_per_day: 0.0,
            average_tracks_per_week: 0.0,
            average_tracks_per_month: 0.0,
            average_tracks_per_year: 0.0,
            best_month: (String::new(), 0),
        }
    }
}

impl Stats {
    pub fn new(
        scrobbles: &[crate::domain::Scrobble],
        time_zone: &TimeZone,
    ) -> Result<Self, DomainError> {
        if scrobbles.is_empty() {
            return Ok(Self::default());
        }
        let dates = scrobbles
            .iter()
            .map(|scrobble| {
                time::local_date(scrobble.timestamp_utc(), time_zone)
                    .map_err(|_| DomainError::InvalidDate(scrobble.timestamp_utc()))
            })
            .collect::<Result<Vec<_>, _>>()?;

        Ok(Self {
            average_tracks_per_day: calculate_daily_average(&dates),
            average_tracks_per_week: calculate_weekly_average(&dates),
            average_tracks_per_month: calculate_monthly_average(&dates),
            average_tracks_per_year: calculate_yearly_average(&dates),
            best_month: calculate_best_month(&dates),
        })
    }
}

fn calculate_daily_average(dates: &[Date]) -> f64 {
    let mut groups: HashMap<Date, i32> = HashMap::new();
    for date in dates {
        *groups.entry(*date).or_insert(0) += 1;
    }
    groups.values().sum::<i32>() as f64 / get_total_days(dates) as f64
}

fn calculate_weekly_average(dates: &[Date]) -> f64 {
    let mut groups: HashMap<i8, i32> = HashMap::new();
    for date in dates {
        *groups.entry(date.iso_week_date().week()).or_insert(0) += 1;
    }
    groups.values().sum::<i32>() as f64 / get_total_weeks(dates)
}

fn calculate_monthly_average(dates: &[Date]) -> f64 {
    let mut groups: HashMap<i8, i32> = HashMap::new();
    for date in dates {
        *groups.entry(date.month()).or_insert(0) += 1;
    }
    groups.values().sum::<i32>() as f64 / get_total_months(dates)
}

fn calculate_yearly_average(dates: &[Date]) -> f64 {
    let mut groups: HashMap<i16, i32> = HashMap::new();
    for date in dates {
        *groups.entry(date.year()).or_insert(0) += 1;
    }
    groups.values().sum::<i32>() as f64 / get_total_years(dates)
}

fn calculate_best_month(dates: &[Date]) -> (String, i32) {
    let mut groups: HashMap<String, i32> = HashMap::new();
    for date in dates {
        *groups
            .entry(date.strftime("%B-%Y").to_string())
            .or_insert(0) += 1;
    }
    groups
        .into_iter()
        .max_by(|(left_month, left_count), (right_month, right_count)| {
            left_count
                .cmp(right_count)
                .then_with(|| right_month.cmp(left_month))
        })
        .unwrap_or_default()
}

fn get_total_days(dates: &[Date]) -> i64 {
    let mut sorted = dates.to_vec();
    sorted.sort_unstable();
    let Some(first) = sorted.first() else {
        return 1;
    };
    let Some(last) = sorted.last() else {
        return 1;
    };
    (last.duration_since(*first).as_secs() / 86_400).max(1)
}

fn get_total_weeks(dates: &[Date]) -> f64 {
    get_total_days(dates) as f64 / (365.0 / 52.0)
}

fn get_total_months(dates: &[Date]) -> f64 {
    get_total_days(dates) as f64 / (365.0 / 12.0)
}

fn get_total_years(dates: &[Date]) -> f64 {
    get_total_days(dates) as f64 / 365.0
}
