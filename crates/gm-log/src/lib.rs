//! # gm-log
//!
//! A small rotating file logger. It exists because the runtime needs a
//! diagnosable trail on disk and the workspace avoids a logging framework for
//! the same reason it avoids `serde`: the required surface is tiny, and an
//! in-house logger that cannot panic the frame loop is easier to reason about
//! than a dependency tree.
//!
//! ```no_run
//! use gm_log::{Level, Logger};
//!
//! let logger = Logger::file("/tmp/g-master.log").unwrap();
//! logger.info("runtime", "streaming started");
//! ```
//!
//! Format: `2026-12-04 14:03:21 INFO  [runtime] streaming started`
//!
//! Rotation happens before a write that would exceed `max_bytes`: the current
//! file becomes `<name>.1` (replacing the previous `.1`), then a fresh file is
//! opened. One generation is enough for an MVP; old runs are not precious.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use gm_render::{unix_now, UtcTime};

/// Default rotation threshold: 4 MiB.
pub const DEFAULT_MAX_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Error = 0,
    Warn = 1,
    Info = 2,
    Debug = 3,
}

impl Level {
    pub fn label(self) -> &'static str {
        match self {
            Self::Error => "ERROR",
            Self::Warn => "WARN ",
            Self::Info => "INFO ",
            Self::Debug => "DEBUG",
        }
    }
}

struct Sink {
    file: Option<File>,
    /// Bytes in the current file, tracked so rotation does not stat per line.
    written: u64,
}

/// A logger shared by the CLI, runtime threads and the web server.
pub struct Logger {
    path: Option<PathBuf>,
    max_bytes: u64,
    min_level: Level,
    sink: Mutex<Sink>,
}

impl Logger {
    /// Log everything `Info` and above to a file, rotating at 4 MiB.
    pub fn file(path: impl AsRef<Path>) -> std::io::Result<Self> {
        Self::with_options(path, DEFAULT_MAX_BYTES, Level::Info)
    }

    pub fn with_options(
        path: impl AsRef<Path>,
        max_bytes: u64,
        min_level: Level,
    ) -> std::io::Result<Self> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let file = OpenOptions::new().create(true).append(true).open(&path)?;
        let written = file.metadata().map(|meta| meta.len()).unwrap_or(0);
        Ok(Self {
            path: Some(path),
            max_bytes,
            min_level,
            sink: Mutex::new(Sink {
                file: Some(file),
                written,
            }),
        })
    }

    /// A logger that only checks level and does not touch the filesystem.
    pub fn disabled() -> Self {
        Self {
            path: None,
            max_bytes: 0,
            min_level: Level::Error,
            sink: Mutex::new(Sink {
                file: None,
                written: 0,
            }),
        }
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn min_level(&self) -> Level {
        self.min_level
    }

    pub fn info(&self, target: &str, message: impl AsRef<str>) {
        let _ = self.log(Level::Info, target, message);
    }

    pub fn warn(&self, target: &str, message: impl AsRef<str>) {
        let _ = self.log(Level::Warn, target, message);
    }

    pub fn error(&self, target: &str, message: impl AsRef<str>) {
        let _ = self.log(Level::Error, target, message);
    }

    /// Write one line. Returns an IO error for diagnostics tests, but the
    /// convenience methods deliberately ignore it: a full disk must not stop a
    /// display session.
    pub fn log(&self, level: Level, target: &str, message: impl AsRef<str>) -> std::io::Result<()> {
        if level > self.min_level {
            return Ok(());
        }
        let line = format!(
            "{} {} [{}] {}\n",
            timestamp(),
            level.label(),
            target,
            message.as_ref()
        );
        let mut sink = match self.sink.lock() {
            Ok(sink) => sink,
            Err(poisoned) => poisoned.into_inner(),
        };
        let Some(path) = &self.path else {
            return Ok(());
        };
        if self.max_bytes > 0 && sink.written + line.len() as u64 > self.max_bytes {
            rotate(path, &mut sink)?;
        }
        if let Some(file) = sink.file.as_mut() {
            file.write_all(line.as_bytes())?;
            sink.written += line.len() as u64;
        }
        Ok(())
    }
}

fn rotate(path: &Path, sink: &mut Sink) -> std::io::Result<()> {
    if let Some(mut file) = sink.file.take() {
        let _ = file.flush();
    }
    let backup = PathBuf::from(format!("{}.1", path.display()));
    let _ = fs::remove_file(&backup);
    fs::rename(path, &backup)?;
    let file = OpenOptions::new().create(true).append(true).open(path)?;
    sink.file = Some(file);
    sink.written = 0;
    Ok(())
}

fn timestamp() -> String {
    let time = UtcTime::from_unix(unix_now());
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        time.year, time.month, time.day, time.hour, time.minute, time.second
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "gm-log-{tag}-{}-{}.log",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    #[test]
    fn writes_formatted_lines() {
        let path = temp_path("basic");
        let logger = Logger::file(&path).unwrap();
        logger.info("runtime", "started");
        logger.error("usb", "device gone");
        drop(logger);

        let text = fs::read_to_string(&path).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].contains(" INFO  [runtime] started"), "{text}");
        assert!(lines[1].contains(" ERROR [usb] device gone"), "{text}");
        let _ = fs::remove_file(path);
    }

    #[test]
    fn filters_below_min_level() {
        let path = temp_path("filter");
        let logger = Logger::with_options(&path, DEFAULT_MAX_BYTES, Level::Warn).unwrap();
        logger.info("runtime", "hidden");
        logger.warn("runtime", "shown");
        drop(logger);

        let text = fs::read_to_string(&path).unwrap();
        assert!(!text.contains("hidden"), "{text}");
        assert!(text.contains("shown"), "{text}");
        let _ = fs::remove_file(path);
    }

    #[test]
    fn rotates_before_exceeding_the_limit() {
        let path = temp_path("rotate");
        // Each line is ~50 bytes; 3 lines fit, the 4th forces a rotation.
        let logger = Logger::with_options(&path, 160, Level::Debug).unwrap();
        for index in 0..6 {
            logger.info("test", format!("line-{index}-padding-padding"));
        }
        drop(logger);

        let backup = PathBuf::from(format!("{}.1", path.display()));
        assert!(backup.exists(), "rotated file should exist");
        let current = fs::read_to_string(&path).unwrap();
        assert!(current.len() <= 160, "{current}");
        assert!(
            !current.contains("line-0-"),
            "oldest lines must be rotated out"
        );
        let rotated = fs::read_to_string(&backup).unwrap();
        assert!(!rotated.is_empty());
        let _ = fs::remove_file(path);
        let _ = fs::remove_file(backup);
    }

    #[test]
    fn disabled_logger_writes_nothing() {
        let logger = Logger::disabled();
        logger.error("test", "noop");
        assert!(logger.path().is_none());
    }
}
