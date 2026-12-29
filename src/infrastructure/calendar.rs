use anyhow::{Context, Result};
use jiff::tz::TimeZone;

use crate::application::ports::Calendar;

/// Supplies the configured time zone (defaults to the system time zone).
#[derive(Clone, Debug)]
pub struct SystemCalendar {
    time_zone: TimeZone,
}

impl SystemCalendar {
    pub fn new() -> Self {
        Self {
            time_zone: TimeZone::system(),
        }
    }

    pub fn from_env() -> Result<Self> {
        match std::env::var("RUSTFM_TIMEZONE") {
            Ok(name) if !name.trim().is_empty() => {
                let time_zone = TimeZone::get(name.trim())
                    .with_context(|| format!("Invalid timezone `{name}`"))?;
                Ok(Self { time_zone })
            }
            _ => Ok(Self::new()),
        }
    }

    pub fn with_time_zone(time_zone: TimeZone) -> Self {
        Self { time_zone }
    }
}

impl Default for SystemCalendar {
    fn default() -> Self {
        Self::new()
    }
}

impl Calendar for SystemCalendar {
    fn time_zone(&self) -> TimeZone {
        self.time_zone.clone()
    }
}
