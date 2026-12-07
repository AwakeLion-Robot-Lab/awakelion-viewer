use std::collections::VecDeque;

use crate::log_record::{LogLevel, LogRecord, level_severity_rank};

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

    pub fn push_batch<I>(&mut self, records: I)
    where
        I: IntoIterator<Item = LogRecord>,
    {
        for record in records {
            self.push(record);
        }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn filter(&self, filter: &LogFilter) -> Vec<SequencedLog> {
        let needle = filter.normalized_query();
        let min_rank = filter.min_severity_rank();
        self.entries
            .iter()
            .filter(|entry| filter.matches_compiled(&entry.record, &needle, min_rank))
            .cloned()
            .collect()
    }

    /// Filters by reference and clones only the rows inside the computed virtual viewport.
    pub fn filter_window(
        &self,
        filter: &LogFilter,
        scroll_top_px: f64,
        viewport_height_px: f64,
        row_height_px: f64,
        overscan_rows: usize,
    ) -> (usize, VirtualWindow, Vec<SequencedLog>) {
        let needle = filter.normalized_query();
        let min_rank = filter.min_severity_rank();
        let matched: Vec<&SequencedLog> = self
            .entries
            .iter()
            .filter(|entry| filter.matches_compiled(&entry.record, &needle, min_rank))
            .collect();
        let total = matched.len();
        let window = VirtualWindow::compute(
            total,
            scroll_top_px,
            viewport_height_px,
            row_height_px,
            overscan_rows,
        );
        let visible = matched[window.start..window.end]
            .iter()
            .map(|entry| (*entry).clone())
            .collect();
        (total, window, visible)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LogFilter {
    pub query: String,
    pub client_id: Option<String>,
    pub hostname: Option<String>,
    pub min_level: Option<String>,
}

impl LogFilter {
    pub fn matches(&self, record: &LogRecord) -> bool {
        let needle = self.normalized_query();
        let min_rank = self.min_severity_rank();
        self.matches_compiled(record, &needle, min_rank)
    }

    fn normalized_query(&self) -> String {
        self.query.trim().to_ascii_lowercase()
    }

    fn min_severity_rank(&self) -> Option<u8> {
        self.min_level.as_deref().and_then(level_severity_rank)
    }

    fn matches_compiled(&self, record: &LogRecord, needle: &str, min_rank: Option<u8>) -> bool {
        if let Some(threshold) = min_rank
            && record
                .level
                .as_ref()
                .and_then(LogLevel::severity_rank)
                .is_none_or(|rank| rank < threshold)
        {
            return false;
        }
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
            .any(|field| contains_ignore_ascii_case(field, needle))
    }
}

pub(crate) fn contains_ignore_ascii_case(haystack: &str, needle_lower: &str) -> bool {
    if needle_lower.is_empty() {
        return true;
    }
    let hay = haystack.as_bytes();
    let ned = needle_lower.as_bytes();
    if ned.len() > hay.len() {
        return false;
    }
    if needle_lower.is_ascii() {
        return hay.windows(ned.len()).any(|window| {
            window
                .iter()
                .zip(ned.iter())
                .all(|(&h, &n)| h.to_ascii_lowercase() == n)
        });
    }
    haystack.to_lowercase().contains(needle_lower)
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
        let safe_viewport = viewport_height_px.max(safe_row_height);
        let total_height_px = (total_items as f64) * safe_row_height;
        let max_scroll_px = (total_height_px - safe_viewport).max(0.0);
        let safe_top = scroll_top_px.clamp(0.0, max_scroll_px);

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
