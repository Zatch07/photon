//! Lightweight in-memory ring buffer + persistent file logger hooked into `tracing`.
//!
//! Captures all `photon`, `sunshine`, and `moonlight` events, writes them to
//! `<app_data_dir>/photon.log`, and streams them live to the UI's **Logs** tab.

use std::collections::VecDeque;
use std::fmt;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use chrono::Local;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};
use tracing::field::{Field, Visit};
use tracing::{Event, Subscriber};
use tracing_subscriber::layer::Context;
use tracing_subscriber::Layer;

pub const EVENT_LOG_ENTRY: &str = "photon://log";
const MAX_ENTRIES: usize = 500;
const MAX_LOG_FILE_BYTES: u64 = 2 * 1024 * 1024; // 2 MiB rotation cap

static GLOBAL_LOGGER: OnceLock<LogStore> = OnceLock::new();

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogEntry {
    pub timestamp: String,
    pub level: String,
    pub target: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LogsSnapshot {
    pub entries: Vec<LogEntry>,
    pub log_file_path: Option<String>,
}

struct LogStoreInner {
    entries: VecDeque<LogEntry>,
    file: Option<File>,
    file_path: Option<PathBuf>,
    app: Option<AppHandle>,
}

pub struct LogStore {
    inner: Mutex<LogStoreInner>,
}

impl LogStore {
    fn new() -> Self {
        Self {
            inner: Mutex::new(LogStoreInner {
                entries: VecDeque::with_capacity(MAX_ENTRIES),
                file: None,
                file_path: None,
                app: None,
            }),
        }
    }

    pub fn global() -> &'static LogStore {
        GLOBAL_LOGGER.get_or_init(LogStore::new)
    }

    /// Attaches the persistent `<app_data_dir>/photon.log` file and live Tauri emitter.
    pub fn attach_runtime(&self, app: AppHandle, log_path: &Path) {
        if let Some(parent) = log_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }

        // Rotate if log file exceeded 2 MiB.
        if let Ok(meta) = std::fs::metadata(log_path) {
            if meta.len() > MAX_LOG_FILE_BYTES {
                let backup = log_path.with_extension("log.old");
                let _ = std::fs::rename(log_path, backup);
            }
        }

        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(log_path)
            .ok();

        #[cfg(unix)]
        if file.is_some() {
            use std::os::unix::fs::PermissionsExt;
            if let Ok(meta) = std::fs::metadata(log_path) {
                let mut perms = meta.permissions();
                perms.set_mode(0o600);
                let _ = std::fs::set_permissions(log_path, perms);
            }
        }

        if let Ok(mut guard) = self.inner.lock() {
            guard.app = Some(app);
            guard.file_path = Some(log_path.to_path_buf());
            guard.file = file;

            // Flush any startup entries collected before `setup()` attached the file.
            let pending: Vec<String> = guard
                .entries
                .iter()
                .map(format_file_line)
                .collect();
            if let Some(ref mut f) = guard.file {
                for line in pending {
                    let _ = writeln!(f, "{line}");
                }
            }
        }
    }

    pub fn push(&self, level: &str, target: &str, message: String) {
        let entry = LogEntry {
            timestamp: Local::now().format("%H:%M:%S%.3f").to_string(),
            level: level.to_owned(),
            target: compact_target(target),
            message,
        };

        let app_clone = if let Ok(mut guard) = self.inner.lock() {
            if let Some(ref mut f) = guard.file {
                let _ = writeln!(f, "{}", format_file_line(&entry));
            }
            if guard.entries.len() >= MAX_ENTRIES {
                guard.entries.pop_front();
            }
            guard.entries.push_back(entry.clone());
            guard.app.clone()
        } else {
            None
        };

        if let Some(app) = app_clone {
            let _ = app.emit(EVENT_LOG_ENTRY, &entry);
        }
    }

    pub fn snapshot(&self) -> LogsSnapshot {
        if let Ok(guard) = self.inner.lock() {
            LogsSnapshot {
                entries: guard.entries.iter().cloned().collect(),
                log_file_path: guard
                    .file_path
                    .as_ref()
                    .map(|p| p.display().to_string()),
            }
        } else {
            LogsSnapshot {
                entries: Vec::new(),
                log_file_path: None,
            }
        }
    }

    pub fn clear(&self) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.entries.clear();
        }
    }
}

/// Convenience helper for logging Sunshine / Moonlight stdout/stderr lines directly.
pub fn record_process_line(source: &str, level: &str, line: &str) {
    let trimmed = line.trim_end();
    if trimmed.is_empty() {
        return;
    }
    LogStore::global().push(level, source, trimmed.to_owned());
}

/// Custom `tracing` layer forwarding all events into `LogStore::global()`.
pub struct BufferLayer;

impl<S: Subscriber> Layer<S> for BufferLayer {
    fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
        let meta = event.metadata();
        let target = meta.target();
        if !target.starts_with("photon") {
            return;
        }
        let mut visitor = MessageVisitor::default();
        event.record(&mut visitor);
        let msg = visitor.finish();
        if !msg.is_empty() {
            LogStore::global().push(meta.level().as_str(), target, msg);
        }
    }
}

#[derive(Default)]
struct MessageVisitor {
    message: Option<String>,
    fields: Vec<String>,
}

impl MessageVisitor {
    fn finish(self) -> String {
        match (self.message, self.fields.is_empty()) {
            (Some(msg), true) => msg,
            (Some(msg), false) => format!("{msg} | {}", self.fields.join(", ")),
            (None, false) => self.fields.join(", "),
            (None, true) => String::new(),
        }
    }
}

impl Visit for MessageVisitor {
    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        let formatted = format!("{value:?}");
        if field.name() == "message" {
            self.message = Some(formatted.trim_matches('"').to_owned());
        } else {
            self.fields.push(format!("{}={formatted}", field.name()));
        }
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "message" {
            self.message = Some(value.to_owned());
        } else {
            self.fields.push(format!("{}={value}", field.name()));
        }
    }
}

fn compact_target(target: &str) -> String {
    target
        .strip_prefix("photon_lib::")
        .or_else(|| target.strip_prefix("photon::"))
        .unwrap_or(target)
        .to_owned()
}

fn format_file_line(entry: &LogEntry) -> String {
    format!(
        "[{}] {:<5} [{}] {}",
        entry.timestamp, entry.level, entry.target, entry.message
    )
}
