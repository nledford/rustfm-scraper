use std::io::{self, Write};

#[cfg(not(target_os = "windows"))]
use num_format::SystemLocale;
use num_format::{Locale, ToFormattedString};

use crate::application::ports::{Reporter, StorageKind};
use crate::domain::{Stats, UserProfile};

/// Writes user-facing status and result output to a writer.
pub struct ConsoleReporter<W: Write> {
    writer: W,
    locale: Locale,
    storage_kind: StorageKind,
}

impl<W: Write> ConsoleReporter<W> {
    pub fn new(writer: W) -> Self {
        Self {
            writer,
            locale: system_locale(),
            storage_kind: StorageKind::File,
        }
    }

    pub fn with_locale(writer: W, locale: Locale) -> Self {
        Self {
            writer,
            locale,
            storage_kind: StorageKind::File,
        }
    }

    pub fn with_storage_kind(mut self, storage_kind: StorageKind) -> Self {
        self.storage_kind = storage_kind;
        self
    }

    pub fn into_inner(self) -> W {
        self.writer
    }
}

#[cfg(not(target_os = "windows"))]
fn system_locale() -> Locale {
    SystemLocale::default()
        .ok()
        .map(|system_locale| locale_from_name(system_locale.name()))
        .unwrap_or(Locale::en)
}

#[cfg(target_os = "windows")]
fn system_locale() -> Locale {
    Locale::en
}

fn locale_from_name(name: &str) -> Locale {
    let prefix = name
        .split(['_', '-', '.'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    prefix
        .get(..2)
        .and_then(|language| Locale::from_name(language).ok())
        .unwrap_or(Locale::en)
}

impl<W: Write> Reporter for ConsoleReporter<W> {
    fn set_storage_kind(&mut self, kind: StorageKind) {
        self.storage_kind = kind;
    }

    fn fetching_profile(&mut self, username: &str) -> io::Result<()> {
        writeln!(self.writer, "Fetching user profile `{username}`...")
    }

    fn profile(&mut self, user: &UserProfile) -> io::Result<()> {
        writeln!(self.writer, "Username: {}", user.name)?;
        writeln!(
            self.writer,
            "Number of scrobbles: {}",
            user.play_count.to_formatted_string(&self.locale)
        )
    }

    fn existing_storage_missing(&mut self, username: &str, kind: StorageKind) -> io::Result<()> {
        match kind {
            StorageKind::Database => {
                writeln!(
                    self.writer,
                    "Existing Sqlite database not found. Creating one now..."
                )
            }
            StorageKind::File => writeln!(
                self.writer,
                "Existing file for `{username}` not found. Creating new file..."
            ),
        }
    }

    fn fetching_tracks(&mut self) -> io::Result<()> {
        writeln!(self.writer, "Fetching recent tracks...")
    }

    fn no_new_tracks(&mut self) -> io::Result<()> {
        writeln!(self.writer, "No new tracks were retrieved from Last.fm")
    }

    fn saving_new_tracks(&mut self, count: usize) -> io::Result<()> {
        let target = match self.storage_kind {
            StorageKind::Database => "database",
            StorageKind::File => "file",
        };
        match count {
            1 => writeln!(self.writer, "Saving one new track to existing {target}..."),
            _ => writeln!(
                self.writer,
                "Saving {} new tracks to existing {target}...",
                count.to_formatted_string(&self.locale)
            ),
        }
    }

    fn saving_tracks(&mut self, count: usize) -> io::Result<()> {
        let target = match self.storage_kind {
            StorageKind::Database => "database",
            StorageKind::File => "file",
        };
        writeln!(
            self.writer,
            "Saving {} tracks to {target}...",
            count.to_formatted_string(&self.locale)
        )
    }

    fn saved(&mut self, total: i32, expected: i32, current_day: bool) -> io::Result<()> {
        if total != expected && !current_day {
            let (location, hint) = match self.storage_kind {
                StorageKind::Database => (
                    "the database",
                    "Please consider replacing the saved history with the `-n` flag.",
                ),
                StorageKind::File => (
                    "the file",
                    "Please consider creating a new file with the new file flag. `-n`",
                ),
            };
            writeln!(
                self.writer,
                "{} scrobbles were saved to {location}, when {} scrobbles were expected.",
                total.to_formatted_string(&self.locale),
                expected.to_formatted_string(&self.locale)
            )?;
            writeln!(self.writer, "{hint}")
        } else {
            match total {
                1 => writeln!(self.writer, "One scrobble saved"),
                _ => writeln!(
                    self.writer,
                    "{} scrobbles saved.",
                    total.to_formatted_string(&self.locale)
                ),
            }
        }
    }

    fn no_saved_file(&mut self, username: &str) -> io::Result<()> {
        match self.storage_kind {
            StorageKind::Database => writeln!(
                self.writer,
                "No saved history in the database for `{username}` exists. Stats cannot be calculated."
            ),
            StorageKind::File => writeln!(
                self.writer,
                "No file for `{username}` exists. Stats cannot be calculated."
            ),
        }
    }

    fn crunching_stats(&mut self, username: &str) -> io::Result<()> {
        writeln!(self.writer, "Crunching stats for {username}...\n")
    }

    fn stats(&mut self, stats: &Stats) -> io::Result<()> {
        writeln!(self.writer, "STATS:\n")?;
        writeln!(
            self.writer,
            "Average Tracks Per Day:   {}",
            stats.average_tracks_per_day
        )?;
        writeln!(
            self.writer,
            "Average Tracks Per Week:  {}",
            stats.average_tracks_per_week
        )?;
        writeln!(
            self.writer,
            "Average Tracks Per Month: {}",
            stats.average_tracks_per_month
        )?;
        writeln!(
            self.writer,
            "Average Tracks Per Year:  {}",
            stats.average_tracks_per_year
        )?;
        writeln!(
            self.writer,
            "Best Month: {} ({} scrobbles)",
            stats.best_month.0,
            stats.best_month.1.to_formatted_string(&self.locale)
        )
    }

    fn export_started(&mut self, destination: &str, dry_run: bool) -> io::Result<()> {
        if dry_run {
            writeln!(self.writer, "Planning export to {destination} (dry run)...")
        } else {
            writeln!(self.writer, "Exporting history to {destination}...")
        }
    }

    fn export_progress(
        &mut self,
        _destination: &str,
        sent: usize,
        failed: usize,
    ) -> io::Result<()> {
        writeln!(
            self.writer,
            "Export progress: {} sent, {} failed",
            sent.to_formatted_string(&self.locale),
            failed.to_formatted_string(&self.locale)
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn export_finished(
        &mut self,
        destination: &str,
        seen: usize,
        planned: usize,
        sent: usize,
        skipped: usize,
        failed: usize,
        dry_run: bool,
    ) -> io::Result<()> {
        if dry_run {
            writeln!(
                self.writer,
                "Dry run for {destination}: {} seen, {} planned, {} already sent, {} failed",
                seen.to_formatted_string(&self.locale),
                planned.to_formatted_string(&self.locale),
                skipped.to_formatted_string(&self.locale),
                failed.to_formatted_string(&self.locale)
            )
        } else {
            writeln!(
                self.writer,
                "Export to {destination} finished: {} seen, {} sent, {} skipped, {} failed",
                seen.to_formatted_string(&self.locale),
                sent.to_formatted_string(&self.locale),
                skipped.to_formatted_string(&self.locale),
                failed.to_formatted_string(&self.locale)
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locale_names_fall_back_safely_for_short_and_unknown_values() {
        assert_eq!(locale_from_name("C"), Locale::en);
        assert_eq!(locale_from_name("en_US.UTF-8"), Locale::en);
        assert_eq!(locale_from_name("fr_FR"), Locale::fr);
        assert_eq!(locale_from_name("not-a-real-locale"), Locale::en);
        assert_eq!(locale_from_name(""), Locale::en);
    }
}
