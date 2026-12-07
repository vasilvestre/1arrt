//! In-memory ring buffer of recent log lines, fed by a `tracing_subscriber::Layer`
//! installed alongside the normal stdout logging (see `src/main.rs`).
//!
//! Every line is redacted (see [`crate::redact::redact_secrets`]) before it ever
//! enters the buffer, so nothing that reaches `GET /api/v1/debug/logs` needs a
//! second look. The buffer is bounded and not configurable: a ring buffer this
//! small needs no tuning knob, and an unbounded one is a memory leak waiting to
//! happen.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, OnceLock};

use tracing::field::{Field, Visit};
use tracing::{Event, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::Context;

/// Fixed cap on buffered lines.
const CAPACITY: usize = 4000;

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct LogLine {
    pub timestamp: String,
    pub level: String,
    pub target: String,
    pub message: String,
}

/// Process-wide ring buffer, shared by the tracing layer that fills it and
/// every `AppState` that reads it. Cheap to clone (an `Arc` underneath).
#[derive(Clone)]
pub struct LogBuffer(Arc<Mutex<VecDeque<LogLine>>>);

impl LogBuffer {
    fn new() -> Self {
        Self(Arc::new(Mutex::new(VecDeque::with_capacity(CAPACITY))))
    }

    /// The single process-wide instance. [`BufferLayer`] writes to it; every
    /// `AppState` reads from it; both get the same buffer regardless of
    /// construction order.
    pub fn global() -> Self {
        static BUFFER: OnceLock<LogBuffer> = OnceLock::new();
        BUFFER.get_or_init(LogBuffer::new).clone()
    }

    fn push(&self, line: LogLine) {
        let mut buf = self.0.lock().unwrap();
        if buf.len() >= CAPACITY {
            buf.pop_front();
        }
        buf.push_back(line);
    }

    /// Buffered lines, oldest first, optionally filtered by level
    /// (case-insensitive exact match, e.g. "WARN") and capped to the last
    /// `tail` lines.
    pub fn snapshot(&self, level: Option<&str>, tail: Option<usize>) -> Vec<LogLine> {
        let buf = self.0.lock().unwrap();
        let mut items: Vec<LogLine> = buf
            .iter()
            .filter(|line| level.is_none_or(|wanted| line.level.eq_ignore_ascii_case(wanted)))
            .cloned()
            .collect();
        if let Some(n) = tail
            && items.len() > n
        {
            items.drain(0..items.len() - n);
        }
        items
    }

    #[cfg(test)]
    pub(crate) fn push_for_test(&self, line: LogLine) {
        self.push(line);
    }
}

/// A `tracing_subscriber::Layer` that captures formatted, redacted log lines
/// into a [`LogBuffer`]. Install it alongside the normal `fmt` layer: both see
/// every event, so stdout logging keeps working unchanged.
pub struct BufferLayer {
    buffer: LogBuffer,
}

impl BufferLayer {
    pub fn new(buffer: LogBuffer) -> Self {
        Self { buffer }
    }
}

#[derive(Default)]
struct MessageVisitor {
    message: String,
    fields: Vec<(String, String)>,
}

impl Visit for MessageVisitor {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            self.message = format!("{value:?}");
        } else {
            self.fields
                .push((field.name().to_string(), format!("{value:?}")));
        }
    }
}

impl<S: Subscriber> Layer<S> for BufferLayer {
    fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
        let mut visitor = MessageVisitor::default();
        event.record(&mut visitor);
        let mut text = visitor.message;
        for (key, value) in &visitor.fields {
            text.push(' ');
            text.push_str(key);
            text.push('=');
            text.push_str(value);
        }
        self.buffer.push(LogLine {
            timestamp: chrono::Utc::now().to_rfc3339(),
            level: event.metadata().level().to_string(),
            target: event.metadata().target().to_string(),
            message: crate::redact::redact_secrets(&text),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tracing_subscriber::prelude::*;

    fn line(level: &str, message: &str) -> LogLine {
        LogLine {
            timestamp: "2024-01-01T00:00:00Z".to_string(),
            level: level.to_string(),
            target: "test".to_string(),
            message: message.to_string(),
        }
    }

    #[test]
    fn caps_at_capacity() {
        let buffer = LogBuffer::new();
        for i in 0..CAPACITY + 50 {
            buffer.push(line("INFO", &format!("line {i}")));
        }
        let snapshot = buffer.snapshot(None, None);
        assert_eq!(snapshot.len(), CAPACITY);
        // oldest entries were evicted; the buffer holds the most recent ones
        assert_eq!(
            snapshot.last().unwrap().message,
            format!("line {}", CAPACITY + 49)
        );
    }

    #[test]
    fn filters_by_level() {
        let buffer = LogBuffer::new();
        buffer.push(line("INFO", "a"));
        buffer.push(line("WARN", "b"));
        buffer.push(line("ERROR", "c"));
        let warnings = buffer.snapshot(Some("warn"), None);
        assert_eq!(warnings.len(), 1);
        assert_eq!(warnings[0].message, "b");
    }

    #[test]
    fn tail_returns_the_last_n_lines() {
        let buffer = LogBuffer::new();
        for i in 0..10 {
            buffer.push(line("INFO", &format!("{i}")));
        }
        let tail = buffer.snapshot(None, Some(3));
        assert_eq!(
            tail.iter().map(|l| l.message.clone()).collect::<Vec<_>>(),
            vec!["7", "8", "9"]
        );
    }

    #[test]
    fn layer_captures_and_redacts_events() {
        let buffer = LogBuffer::new();
        let subscriber = tracing_subscriber::registry().with(BufferLayer::new(buffer.clone()));
        tracing::subscriber::with_default(subscriber, || {
            tracing::warn!(apikey = "deadbeef1234", "indexer call failed");
        });
        let lines = buffer.snapshot(None, None);
        assert_eq!(lines.len(), 1);
        assert!(!lines[0].message.contains("deadbeef1234"), "{lines:?}");
        assert_eq!(lines[0].level, "WARN");
    }
}
