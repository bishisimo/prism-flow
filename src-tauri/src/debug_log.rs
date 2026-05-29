use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use serde::Serialize;
use tauri::{AppHandle, Emitter};

const MAX_ENTRIES: usize = 500;

#[derive(Debug, Clone, Serialize)]
pub struct DebugLogEntry {
    pub timestamp: String,
    pub level: String,
    pub target: String,
    pub message: String,
}

pub struct DebugLogBuffer {
    entries: Mutex<VecDeque<DebugLogEntry>>,
    app_handle: parking_lot::RwLock<Option<AppHandle>>,
}

impl DebugLogBuffer {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            entries: Mutex::new(VecDeque::with_capacity(MAX_ENTRIES)),
            app_handle: parking_lot::RwLock::new(None),
        })
    }

    pub fn set_app_handle(&self, handle: AppHandle) {
        *self.app_handle.write() = Some(handle);
    }

    pub fn push(&self, entry: DebugLogEntry) {
        {
            let mut entries = self.entries.lock().unwrap();
            if entries.len() >= MAX_ENTRIES {
                entries.pop_front();
            }
            entries.push_back(entry.clone());
        }
        if let Some(handle) = self.app_handle.read().as_ref() {
            let _ = handle.emit("gateway:debug_log", &entry);
        }
    }

    pub fn list(&self) -> Vec<DebugLogEntry> {
        self.entries.lock().unwrap().iter().cloned().collect()
    }

    pub fn clear(&self) {
        self.entries.lock().unwrap().clear();
    }
}

/// tracing Layer that captures log records into a `DebugLogBuffer`.
pub struct DebugLogLayer {
    buffer: Arc<DebugLogBuffer>,
}

impl DebugLogLayer {
    pub fn new(buffer: Arc<DebugLogBuffer>) -> Self {
        Self { buffer }
    }
}

impl<S> tracing_subscriber::Layer<S> for DebugLogLayer
where
    S: tracing::Subscriber,
{
    fn on_event(
        &self,
        event: &tracing::Event<'_>,
        _ctx: tracing_subscriber::layer::Context<'_, S>,
    ) {
        let metadata = event.metadata();
        let level = match *metadata.level() {
            tracing::Level::ERROR => "ERROR",
            tracing::Level::WARN => "WARN",
            tracing::Level::INFO => "INFO",
            tracing::Level::DEBUG => "DEBUG",
            tracing::Level::TRACE => "TRACE",
        };

        let mut visitor = FieldVisitor {
            message: String::new(),
            fields: Vec::new(),
        };
        event.record(&mut visitor);

        let full_msg = if visitor.fields.is_empty() {
            visitor.message
        } else if visitor.message.is_empty() {
            visitor.fields.join(", ")
        } else {
            format!("{} [{}]", visitor.message, visitor.fields.join(", "))
        };

        let entry = DebugLogEntry {
            timestamp: chrono::Utc::now().format("%H:%M:%S%.3f").to_string(),
            level: level.to_string(),
            target: metadata.target().to_string(),
            message: full_msg,
        };

        self.buffer.push(entry);
    }
}

struct FieldVisitor {
    message: String,
    fields: Vec<String>,
}

impl tracing::field::Visit for FieldVisitor {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        let s = format!("{:?}", value);
        // Strip outer quotes from message-like debug output
        let display = if field.name() == "message" {
            s.trim_matches('"').to_string()
        } else {
            format!("{}={}", field.name(), s)
        };

        if field.name() == "message" {
            self.message = display;
        } else {
            self.fields.push(display);
        }
    }

    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        if field.name() == "message" {
            self.message = value.to_string();
        } else {
            self.fields.push(format!("{}={}", field.name(), value));
        }
    }
}
