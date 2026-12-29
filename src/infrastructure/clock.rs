use crate::application::ports::Clock;

/// Reads the current UTC time from the system clock.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemClock;

impl SystemClock {
    pub fn new() -> Self {
        Self
    }
}

impl Clock for SystemClock {
    fn now_unix(&self) -> i64 {
        jiff::Timestamp::now().as_second()
    }

    fn today_start_unix(&self) -> i64 {
        self.now_unix().div_euclid(86_400) * 86_400
    }
}
