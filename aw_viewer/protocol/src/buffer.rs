use std::collections::VecDeque;

use crate::log_record::LogRecord;

#[derive(Debug, Clone, PartialEq)]
pub struct SequencedLog {
    pub id: u64,
    pub record: LogRecord,
}

#[derive(Debug, Clone)]
pub struct LogRingBuffer {
    entries: VecDeque<SequencedLog>,
    capacity: usize,
    next_id: u64,
}

impl LogRingBuffer {
    pub fn new(capacity: usize) -> Self {
        assert!(capacity > 0, "LogRingBuffer capacity must be positive");
        Self {
            entries: VecDeque::with_capacity(capacity.min(4096)),
            capacity,
            next_id: 1,
        }
    }

    pub fn push(&mut self, record: LogRecord) -> u64 {
        let id = self.next_id;
        self.next_id += 1;

        if self.entries.len() >= self.capacity {
            let overflow = self.entries.len() + 1 - self.capacity;
            self.entries.drain(0..overflow);
        }
        self.entries.push_back(SequencedLog { id, record });
        id
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn filter(&self, filter: &LogFilter) -> Vec<SequencedLog> {
        self.entries
            .iter()
            .filter(|entry| filter.matches(&entry.record))
            .cloned()
            .collect()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LogFilter {
    pub query: String,
    pub client_id: Option<String>,
    pub hostname: Option<String>,
}

impl LogFilter {
    pub fn matches(&self, record: &LogRecord) -> bool {
        if let Some(selected_client) = &self.client_id
            && record.client_id.as_deref() != Some(selected_client.as_str())
        {
            return false;
        }
        if let Some(selected_host) = &self.hostname {
            let record_host = record.hostname.as_deref().or(record.client_id.as_deref());
            if record_host != Some(selected_host.as_str()) {
                return false;
            }
        }

        let needle = self.query.trim().to_ascii_lowercase();
        if needle.is_empty() {
            return true;
        }

        let fields = [
            Some(record.msg.as_str()),
            record.level_str(),
            record.tid.as_deref(),
            record.file_name.as_deref(),
            record.function_name.as_deref(),
            record.client_id.as_deref(),
            record.hostname.as_deref(),
        ];

        fields
            .into_iter()
            .flatten()
            .any(|field| field.to_ascii_lowercase().contains(&needle))
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VirtualWindow {
    pub start: usize,
    pub end: usize,
    pub top_padding_px: f64,
    pub bottom_padding_px: f64,
}

impl VirtualWindow {
    pub fn compute(
        total_items: usize,
        scroll_top_px: f64,
        viewport_height_px: f64,
        row_height_px: f64,
        overscan_rows: usize,
    ) -> Self {
        let safe_row_height = row_height_px.max(1.0);
        let safe_top = scroll_top_px.max(0.0);
        let safe_viewport = viewport_height_px.max(safe_row_height);

        let visible_count = (safe_viewport / safe_row_height).ceil() as usize;
        let raw_start = (safe_top / safe_row_height).floor() as usize;
        let start = raw_start.saturating_sub(overscan_rows).min(total_items);
        let end = raw_start
            .saturating_add(visible_count)
            .saturating_add(overscan_rows)
            .min(total_items);

        Self {
            start,
            end,
            top_padding_px: (start as f64) * safe_row_height,
            bottom_padding_px: (total_items.saturating_sub(end) as f64) * safe_row_height,
        }
    }
}
