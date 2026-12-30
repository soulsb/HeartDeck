//! The error log: a small text file that a user can attach to a bug report.
//!
//! Only HeartDeck's own messages get in. Libraries log packets and device names, and those
//! must not end up in a file that people send to each other. For the same reason our own
//! messages never contain the heart rate or the name of the sensor.

use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::Mutex,
};

use chrono::Local;
use log::{Level, LevelFilter, Log, Metadata, Record};

const MAX_SIZE: u64 = 512 * 1024;

pub struct LogFile {
    path: PathBuf,
    file: Mutex<Option<File>>,
}

impl LogFile {
    pub fn new(dir: &Path) -> Self {
        let path = dir.join("heartdeck.log");
        let _ = fs::create_dir_all(dir);
        let file = open(&path);
        Self {
            path,
            file: Mutex::new(file),
        }
    }

    /// Makes this the log of the whole program, panics included.
    pub fn install(self) {
        if log::set_boxed_logger(Box::new(self)).is_ok() {
            log::set_max_level(LevelFilter::Info);
            let default = std::panic::take_hook();
            std::panic::set_hook(Box::new(move |info| {
                log::error!("panic: {info}");
                default(info);
            }));
        }
    }

    fn write(&self, line: &str) {
        let mut file = self.file.lock().unwrap_or_else(|e| e.into_inner());
        let Some(current) = file.as_mut() else { return };
        let _ = current.write_all(line.as_bytes());
        if current.metadata().is_ok_and(|m| m.len() > MAX_SIZE) {
            // Windows cannot rename an open file.
            *file = None;
            let _ = fs::rename(&self.path, old(&self.path));
            *file = open(&self.path);
        }
    }
}

fn open(path: &Path) -> Option<File> {
    OpenOptions::new().create(true).append(true).open(path).ok()
}

fn old(path: &Path) -> PathBuf {
    path.with_extension("old.log")
}

/// Everything that is still kept, oldest first.
pub fn collect(dir: &Path) -> String {
    let path = dir.join("heartdeck.log");
    [old(&path), path]
        .iter()
        .filter_map(|p| fs::read(p).ok())
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .collect()
}

impl Log for LogFile {
    fn enabled(&self, metadata: &Metadata) -> bool {
        metadata.level() <= Level::Info && metadata.target().starts_with("heartdeck")
    }

    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let time = Local::now().format("%Y-%m-%d %H:%M:%S%.3f");
        let message = record.args().to_string().replace('\n', "\n    ");
        let line = format!("{time} {:<5} {message}\n", record.level());
        if cfg!(debug_assertions) {
            eprint!("{line}");
        }
        self.write(&line);
    }

    fn flush(&self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(log: &LogFile, target: &str, text: &str) {
        log.log(
            &Record::builder()
                .level(Level::Warn)
                .target(target)
                .args(format_args!("{text}"))
                .build(),
        );
    }

    #[test]
    fn only_own_messages_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        let log = LogFile::new(dir.path());
        message(&log, "heartdeck_core::ble", "first\nsecond");
        message(&log, "btleplug::winrt", "Polar H10 0x2a37 [0, 72]");
        let text = collect(dir.path());
        assert!(text.contains("WARN  first\n    second\n"), "{text}");
        assert!(!text.contains("Polar"));
    }

    #[test]
    fn the_file_does_not_grow_forever() {
        let dir = tempfile::tempdir().unwrap();
        let log = LogFile::new(dir.path());
        let long = "x".repeat(100 * 1024);
        for _ in 0..20 {
            message(&log, "heartdeck", &long);
        }
        message(&log, "heartdeck", "the last one");
        let text = collect(dir.path());
        assert!(text.len() < 1300 * 1024 && text.ends_with("the last one\n"));
    }
}
