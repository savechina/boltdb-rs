//! Diagnostic logger surface and internal dispatch policy (FR-067a/FR-067b).
//!
//! An installed [`Logger`] receives engine messages directly. When no logger
//! is installed, engine diagnostics are forwarded to the Rust `log` facade at
//! target `"boltdb"`; the facade stays silent until an application installs a
//! backend such as `env_logger` or `tracing-log`.

use std::fmt;
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use parking_lot::Mutex;

/// Pluggable diagnostic sink installed through [`crate::Options::logger`].
///
/// The required methods receive pre-built formatting arguments so an installed
/// logger controls its own output layout. The `*f` methods are defaulted
/// aliases retained for parity with bbolt v1.4.0's `Logger` interface.
pub trait Logger: Send + Sync {
    /// Write a debug-level diagnostic.
    fn debug(&self, args: fmt::Arguments<'_>);

    /// Write an error-level diagnostic.
    fn error(&self, args: fmt::Arguments<'_>);

    /// Write an info-level diagnostic.
    fn info(&self, args: fmt::Arguments<'_>);

    /// Write a warning-level diagnostic.
    fn warning(&self, args: fmt::Arguments<'_>);

    /// Write a fatal-level diagnostic and terminate the process.
    ///
    /// # Process exit
    ///
    /// Implementations terminate the process after emitting the diagnostic.
    fn fatal(&self, args: fmt::Arguments<'_>);

    /// Write a panic-level diagnostic and panic with its message.
    ///
    /// # Panics
    ///
    /// Implementations panic with the formatted message after emitting it.
    /// This is the direct-call bbolt-parity exception in Constitution VI;
    /// engine paths never call this method.
    fn panic(&self, args: fmt::Arguments<'_>);

    /// Defaulted alias for [`Logger::debug`].
    fn debugf(&self, args: fmt::Arguments<'_>) {
        self.debug(args);
    }

    /// Defaulted alias for [`Logger::error`].
    fn errorf(&self, args: fmt::Arguments<'_>) {
        self.error(args);
    }

    /// Defaulted alias for [`Logger::info`].
    fn infof(&self, args: fmt::Arguments<'_>) {
        self.info(args);
    }

    /// Defaulted alias for [`Logger::warning`].
    fn warningf(&self, args: fmt::Arguments<'_>) {
        self.warning(args);
    }

    /// Defaulted alias for [`Logger::fatal`].
    fn fatalf(&self, args: fmt::Arguments<'_>) {
        self.fatal(args);
    }

    /// Defaulted alias for [`Logger::panic`].
    fn panicf(&self, args: fmt::Arguments<'_>) {
        self.panic(args);
    }

    /// Whether this logger discards every message (the internal discard sink).
    fn is_discard(&self) -> bool {
        false
    }
}

/// Crate-private sink used when no options logger is installed.
struct DiscardLogger;

impl Logger for DiscardLogger {
    fn debug(&self, _args: fmt::Arguments<'_>) {}
    fn error(&self, _args: fmt::Arguments<'_>) {}
    fn info(&self, _args: fmt::Arguments<'_>) {}
    fn warning(&self, _args: fmt::Arguments<'_>) {}
    fn fatal(&self, _args: fmt::Arguments<'_>) {}
    fn panic(&self, _args: fmt::Arguments<'_>) {}
    fn is_discard(&self) -> bool {
        true
    }
}

static DISCARD_LOGGER: OnceLock<Arc<dyn Logger>> = OnceLock::new();

pub(crate) fn discard_logger() -> &'static Arc<dyn Logger> {
    DISCARD_LOGGER.get_or_init(|| Arc::new(DiscardLogger))
}

/// Default stderr logger writing `LEVEL: message` lines.
///
/// The default constructor writes to stderr with timestamps and debug output
/// disabled. [`DefaultLogger::with_writer`] captures output in tests or
/// applications, [`DefaultLogger::enable_timestamps`] prefixes UTC
/// `YYYY/MM/DD HH:MM:SS ` timestamps, and [`DefaultLogger::enable_debug`]
/// enables debug-level lines.
pub struct DefaultLogger {
    /// Serialized output sink; defaults to standard error.
    writer: Mutex<Box<dyn Write + Send>>,
    /// Whether each line carries the UTC `YYYY/MM/DD HH:MM:SS ` timestamp.
    timestamps: AtomicBool,
    /// Whether debug-level messages are emitted.
    debug: AtomicBool,
}

impl DefaultLogger {
    /// Create a logger writing `LEVEL: message` lines to standard error.
    pub fn new() -> Self {
        Self::with_writer(Box::new(std::io::stderr()))
    }

    /// Create a logger writing to the supplied sink.
    ///
    /// The sink type is captured generically; callers do not pass a public
    /// `dyn` object (FR-034/CD-13).
    pub fn with_writer<W: Write + Send + 'static>(writer: W) -> Self {
        Self {
            writer: Mutex::new(Box::new(writer)),
            timestamps: AtomicBool::new(false),
            debug: AtomicBool::new(false),
        }
    }

    /// Prefix each line with a UTC `YYYY/MM/DD HH:MM:SS ` timestamp.
    pub fn enable_timestamps(&self) {
        self.timestamps.store(true, Ordering::Release);
    }

    /// Emit debug-level messages.
    pub fn enable_debug(&self) {
        self.debug.store(true, Ordering::Release);
    }

    fn write_line(&self, level: &str, message: &str) {
        let mut line = String::with_capacity(message.len() + 16);
        self.push_prefix(&mut line);
        line.push_str(level);
        line.push_str(": ");
        line.push_str(message);
        line.push('\n');
        self.write_text(&line);
    }

    fn write_raw(&self, message: &str) {
        let mut line = String::with_capacity(message.len() + 24);
        self.push_prefix(&mut line);
        line.push_str(message);
        line.push('\n');
        self.write_text(&line);
    }

    fn push_prefix(&self, line: &mut String) {
        if self.timestamps.load(Ordering::Acquire) {
            line.push_str(&utc_timestamp());
            line.push(' ');
        }
    }

    fn write_text(&self, text: &str) {
        let mut writer = self.writer.lock();
        let _ = writer.write_all(text.as_bytes());
        let _ = writer.flush();
    }
}

impl Default for DefaultLogger {
    fn default() -> Self {
        Self::new()
    }
}

impl Logger for DefaultLogger {
    fn debug(&self, args: fmt::Arguments<'_>) {
        if self.debug.load(Ordering::Acquire) {
            self.write_line("DEBUG", &args.to_string());
        }
    }

    fn error(&self, args: fmt::Arguments<'_>) {
        self.write_line("ERROR", &args.to_string());
    }

    fn info(&self, args: fmt::Arguments<'_>) {
        self.write_line("INFO", &args.to_string());
    }

    fn warning(&self, args: fmt::Arguments<'_>) {
        self.write_line("WARN", &args.to_string());
    }

    /// Write a fatal-level line and terminate the process.
    ///
    /// # Process exit
    ///
    /// Exits the current process with status 1 after writing the `FATAL:` line.
    fn fatal(&self, args: fmt::Arguments<'_>) {
        self.write_line("FATAL", &args.to_string());
        std::process::exit(1);
    }

    /// Write a panic-level line and panic with its message.
    ///
    /// # Panics
    ///
    /// Panics with the formatted message after writing it. This is the
    /// direct-call bbolt-parity exception in Constitution VI; engine paths
    /// never call this method.
    #[allow(clippy::panic)]
    fn panic(&self, args: fmt::Arguments<'_>) {
        let message = args.to_string();
        self.write_raw(&message);
        // INVARIANT: DefaultLogger::panic is the single user-invoked reference panic path (PANIC-ALLOW).
        panic!("{message}");
    }
}

/// Engine diagnostic levels (the engine never emits fatal or panic levels).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Level {
    /// Debug-level engine tracing.
    Debug,
    /// Informational lifecycle events.
    Info,
    /// Warnings (reserved for the logger interface; engine sites emit debug,
    /// info, and error only).
    #[allow(dead_code)]
    Warning,
    /// Operational errors.
    Error,
}

impl Level {
    fn log_level(self) -> log::Level {
        match self {
            Self::Debug => log::Level::Debug,
            Self::Info => log::Level::Info,
            Self::Warning => log::Level::Warn,
            Self::Error => log::Level::Error,
        }
    }
}

/// Dispatch one engine diagnostic through the single CD-14 policy.
///
/// An installed logger with `!is_discard()` receives the formatted arguments
/// and nothing reaches the `log` facade. Otherwise the message is sent to the
/// facade at target `"boltdb"`, where it remains silent until an application
/// installs a backend.
pub(crate) fn emit(logger: &Arc<dyn Logger>, level: Level, args: fmt::Arguments<'_>) {
    if !logger.is_discard() {
        match level {
            Level::Debug => logger.debug(args),
            Level::Info => logger.info(args),
            Level::Warning => logger.warning(args),
            Level::Error => logger.error(args),
        }
        return;
    }
    match level {
        Level::Debug => log::log!(target: "boltdb", log::Level::Debug, "{args}"),
        Level::Info => log::log!(target: "boltdb", log::Level::Info, "{args}"),
        Level::Warning => log::log!(target: "boltdb", log::Level::Warn, "{args}"),
        Level::Error => log::log!(target: "boltdb", log::Level::Error, "{args}"),
    }
}

pub(crate) fn log_enabled(logger: Option<&Arc<dyn Logger>>, level: Level) -> bool {
    if logger.is_some_and(|logger| !logger.is_discard()) {
        return true;
    }
    log::log_enabled!(target: "boltdb", level.log_level())
}

pub(crate) fn log_with(logger: Option<&Arc<dyn Logger>>, level: Level, args: fmt::Arguments<'_>) {
    let logger = logger.unwrap_or_else(|| discard_logger());
    emit(logger, level, args);
}

pub(crate) fn go_error(value: &impl fmt::Display) -> String {
    let text = value.to_string();
    #[cfg(windows)]
    {
        // Windows syscall text from Go preserves the leading capital
        // ("The system cannot find the path specified.").
        text
    }
    #[cfg(not(windows))]
    {
        let mut chars = text.chars();
        let Some(first) = chars.next() else {
            return text;
        };
        let mut out = String::with_capacity(text.len());
        out.extend(first.to_lowercase());
        out.extend(chars);
        out
    }
}

fn utc_timestamp() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    let days = seconds.div_euclid(86_400);
    let seconds_of_day = seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = seconds_of_day / 3600;
    let minute = (seconds_of_day % 3600) / 60;
    let second = seconds_of_day % 60;
    format!("{year:04}/{month:02}/{day:02} {hour:02}:{minute:02}:{second:02}")
}

fn civil_from_days(days_since_epoch: i64) -> (i64, u32, u32) {
    let z = days_since_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * month_prime + 2) / 5 + 1) as u32;
    let month = if month_prime < 10 {
        month_prime + 3
    } else {
        month_prime - 9
    } as u32;
    let year = if month <= 2 { year + 1 } else { year };
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::RecordingLogger;

    #[test]
    fn emit_routes_to_installed_logger() {
        let recording = Arc::new(RecordingLogger::new());
        let logger: Arc<dyn Logger> = recording.clone();
        emit(&logger, Level::Warning, format_args!("warn {}", 1));
        assert_eq!(recording.lines(), vec!["WARN: warn 1".to_owned()]);
    }

    // Independent Gregorian oracle: advance one month at a time from
    // 0000-01-01, 719528 days before 1970-01-01, including negative eras.
    #[test]
    fn mutation_guard_logger_gregorian_boundaries() {
        let mut days = -719_528 - 2 * 146_097;
        for year in -800..=2400 {
            for month in 1..=12 {
                let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
                let length = match month {
                    2 if leap => 29,
                    2 => 28,
                    4 | 6 | 9 | 11 => 30,
                    _ => 31,
                };
                assert_eq!(civil_from_days(days), (year, month, 1));
                days += i64::from(length);
                assert_eq!(civil_from_days(days - 1), (year, month, length));
            }
        }
    }
}
