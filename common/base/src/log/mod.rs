use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan, Zoned};

use crate::protocol::{LogLevel, LogSource, SessionId};

/// How many months, by the calendar, the lines of a day are kept.
const KEPT_MONTHS: i32 = 6;

/// One line to record.
pub struct Entry<'a> {
    /// When the line was recorded, in milliseconds since the start of 1970.
    pub time: u64,
    pub level: LogLevel,
    pub source: LogSource,
    /// The session the line is about, when it is about one.
    pub session: Option<SessionId>,
    pub text: &'a str,
}

/// The time zone this PC is set to.
#[must_use]
pub fn system_zone() -> TimeZone {
    TimeZone::system()
}

/// The line as it is written, with its time in `zone`:
/// `2026-11-29T18:10:05.161+09:00 [info] [vpn] 0123456789 text`. A line about no session has no
/// session ID.
///
/// # Panics
///
/// Panics if the entry's time is beyond the calendar.
#[must_use]
pub fn line(entry: &Entry<'_>, zone: &TimeZone) -> String {
    let time = local(entry.time, zone);
    let level = match entry.level {
        LogLevel::Info => "info",
        LogLevel::Error => "error",
    };
    let source = match entry.source {
        LogSource::Vpn => "vpn",
        LogSource::Helper => "helper",
        LogSource::App => "app",
    };
    let session = entry
        .session
        .map_or_else(String::new, |session| format!("{session} "));
    format!(
        "{} [{level}] [{source}] {session}{}",
        time.strftime("%Y-%m-%dT%H:%M:%S%.3f%:z"),
        entry.text
    )
}

fn local(time: u64, zone: &TimeZone) -> Zoned {
    i64::try_from(time)
        .ok()
        .and_then(|time| Timestamp::from_millisecond(time).ok())
        .expect("a time within the calendar")
        .to_zoned(zone.clone())
}

/// The log folder of one program. Under it each day has a folder and each hour that has lines a
/// file: `2026/11/29/2026-11-29_18.log`.
pub struct LogFolder {
    root: PathBuf,
    /// The permissions a file is made with.
    #[cfg(unix)]
    mode: u32,
    open: Option<Open>,
    seen: HashSet<u64>,
}

struct Open {
    date: Date,
    hour: i8,
    file: File,
    empty: bool,
}

impl LogFolder {
    /// The log folder at `root`. Nothing is made or touched until a line is written.
    #[must_use]
    pub fn new(root: PathBuf) -> Self {
        Self {
            root,
            #[cfg(unix)]
            mode: 0o666,
            open: None,
            seen: HashSet::new(),
        }
    }

    /// The log folder at `root`, whose files are made for their owner alone to read and write.
    /// Nothing is made or touched until a line is written.
    #[cfg(unix)]
    #[must_use]
    pub fn private(root: PathBuf) -> Self {
        Self {
            mode: 0o600,
            ..Self::new(root)
        }
    }

    /// Writes one line to the file of its hour, by the time in `zone`. The first line of a session
    /// comes after two empty lines, unless its file has no line before it.
    ///
    /// # Errors
    ///
    /// Returns the error when the line could not be written.
    ///
    /// # Panics
    ///
    /// Panics if the entry's time is beyond the calendar.
    pub fn append(&mut self, entry: &Entry<'_>, zone: &TimeZone) -> io::Result<()> {
        let time = local(entry.time, zone);
        let (date, hour) = (time.date(), time.hour());
        let open = match self.open.take() {
            Some(open) if open.date == date && open.hour == hour => open,
            _ => self.open_hour(date, hour)?,
        };
        let open = self.open.insert(open);
        let new_session = entry
            .session
            .is_some_and(|session| !self.seen.contains(&session.0));
        let gap = if new_session && !open.empty {
            "\n\n"
        } else {
            ""
        };
        open.file
            .write_all(format!("{gap}{}\n", line(entry, zone)).as_bytes())?;
        open.empty = false;
        if let Some(session) = entry.session {
            self.seen.insert(session.0);
        }
        Ok(())
    }

    /// Deletes the days kept too long, as of the time `now` in `zone`.
    ///
    /// # Panics
    ///
    /// Panics if `now` is beyond the calendar.
    pub fn discard_old(&self, now: u64, zone: &TimeZone) {
        discard_old(&self.root, local(now, zone).date());
    }

    /// Opens the file of an hour, making the log folder and the folders of the year, month and day
    /// when they are not there.
    fn open_hour(&self, date: Date, hour: i8) -> io::Result<Open> {
        let day = day_of(&self.root, date);
        fs::create_dir_all(&day)?;
        let mut options = OpenOptions::new();
        options.append(true).create(true);
        #[cfg(unix)]
        options.mode(self.mode);
        let file = options.open(day.join(format!("{date}_{hour:02}.log")))?;
        let empty = file.metadata()?.len() == 0;
        Ok(Open {
            date,
            hour,
            file,
            empty,
        })
    }
}

fn day_of(root: &Path, date: Date) -> PathBuf {
    root.join(format!("{:04}", date.year()))
        .join(format!("{:02}", date.month()))
        .join(format!("{:02}", date.day()))
}

/// Deletes the folders of the days more than `KEPT_MONTHS` months before `today`, and the folders
/// of the months and years that have no day left. A folder that cannot be deleted stays for the
/// next time.
fn discard_old(root: &Path, today: Date) {
    let oldest_kept = today.saturating_sub(KEPT_MONTHS.months());
    for (year, year_folder) in numbered(root) {
        for (month, month_folder) in numbered(&year_folder) {
            for (day, day_folder) in numbered(&month_folder) {
                let date = i16::try_from(year)
                    .ok()
                    .zip(i8::try_from(month).ok())
                    .zip(i8::try_from(day).ok())
                    .and_then(|((year, month), day)| Date::new(year, month, day).ok());
                if date.is_some_and(|date| date < oldest_kept) {
                    let _ = fs::remove_dir_all(day_folder);
                }
            }
            let _ = fs::remove_dir(month_folder);
        }
        let _ = fs::remove_dir(year_folder);
    }
}

/// The folders in `folder` whose names are numbers, each with its number. A link to a folder is
/// not one of them.
fn numbered(folder: &Path) -> Vec<(u32, PathBuf)> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter_map(|entry| {
            let number = entry.file_name().to_str()?.parse().ok()?;
            Some((number, entry.path()))
        })
        .collect()
}

#[cfg(test)]
mod tests;
