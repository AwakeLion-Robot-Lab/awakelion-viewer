use std::collections::{BTreeMap, HashMap, VecDeque};

use crate::buffer::contains_ignore_ascii_case;
use crate::wire::{PayloadFormat, TopicSample, TransportKind};

const DEFAULT_RATE_WINDOW_MS: f64 = 5000.0;
const DEFAULT_MAX_RATE_SAMPLES: usize = 128;

#[derive(Debug, Clone, PartialEq)]
pub struct TopicSnapshot {
    pub key: String,
    pub client_id: String,
    pub hostname: String,
    pub topic: String,
    pub transport: Option<TransportKind>,
    pub format: Option<PayloadFormat>,
    pub schema: Option<String>,
    pub sample_count: u64,
    pub rate_hz: f64,
    pub timestamp_text: String,
    pub payload_pretty: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TopicFilter {
    pub query: String,
    pub client_id: Option<String>,
    pub hostname: Option<String>,
}

impl TopicFilter {
    pub fn matches(&self, entry: &TopicSnapshot) -> bool {
        let needle = self.normalized_query();
        self.matches_with_needle(entry, &needle)
    }

    fn normalized_query(&self) -> String {
        self.query.trim().to_ascii_lowercase()
    }

    fn matches_with_needle(&self, entry: &TopicSnapshot, needle: &str) -> bool {
        if let Some(selected_client) = &self.client_id
            && entry.client_id != *selected_client
        {
            return false;
        }
        if let Some(selected_host) = &self.hostname
            && entry.hostname != *selected_host
        {
            return false;
        }

        if needle.is_empty() {
            return true;
        }

        contains_ignore_ascii_case(&entry.topic, needle)
            || contains_ignore_ascii_case(&entry.client_id, needle)
            || contains_ignore_ascii_case(&entry.hostname, needle)
            || entry
                .schema
                .as_deref()
                .is_some_and(|s| contains_ignore_ascii_case(s, needle))
            || entry
                .transport
                .is_some_and(|t| contains_ignore_ascii_case(t.short_label(), needle))
            || entry
                .format
                .is_some_and(|f| contains_ignore_ascii_case(f.short_label(), needle))
            || contains_ignore_ascii_case(&entry.payload_pretty, needle)
    }
}

#[derive(Debug, Clone)]
struct TrackedTopic {
    snapshot: TopicSnapshot,
    window_ms: VecDeque<f64>,
}

#[derive(Debug, Clone)]
pub struct TopicTracker {
    entries: BTreeMap<String, TrackedTopic>,
    rate_window_ms: f64,
    max_rate_samples: usize,
}

impl Default for TopicTracker {
    fn default() -> Self {
        Self::new(DEFAULT_RATE_WINDOW_MS, DEFAULT_MAX_RATE_SAMPLES)
    }
}

impl TopicTracker {
    pub fn new(rate_window_ms: f64, max_rate_samples: usize) -> Self {
        assert!(rate_window_ms > 0.0, "rate_window_ms must be positive");
        assert!(max_rate_samples >= 2, "max_rate_samples must be at least 2");
        Self {
            entries: BTreeMap::new(),
            rate_window_ms,
            max_rate_samples,
        }
    }

    pub fn record(
        &mut self,
        sample: &TopicSample,
        now_ms: f64,
        timestamp_text: String,
    ) -> &TopicSnapshot {
        self.record_inner(sample, now_ms, timestamp_text, true)
    }

    /// Applies a burst of samples while pretty-printing only the final payload per topic key.
    pub fn record_batch(&mut self, samples: &[(TopicSample, f64, String)]) {
        if samples.is_empty() {
            return;
        }
        let mut last_index_by_key: HashMap<(&str, &str), usize> =
            HashMap::with_capacity(samples.len());
        for (idx, (sample, _, _)) in samples.iter().enumerate() {
            let client_id = sample.client_id.as_deref().unwrap_or("default");
            last_index_by_key.insert((client_id, sample.topic.as_str()), idx);
        }

        for (idx, (sample, now_ms, timestamp_text)) in samples.iter().enumerate() {
            let client_id = sample.client_id.as_deref().unwrap_or("default");
            let is_last = last_index_by_key
                .get(&(client_id, sample.topic.as_str()))
                .copied()
                == Some(idx);
            self.record_inner(sample, *now_ms, timestamp_text.clone(), is_last);
        }
    }

    fn record_inner(
        &mut self,
        sample: &TopicSample,
        now_ms: f64,
        timestamp_text: String,
        format_payload: bool,
    ) -> &TopicSnapshot {
        let client_id = sample
            .client_id
            .clone()
            .unwrap_or_else(|| "default".to_string());
        let hostname = sample
            .hostname
            .clone()
            .filter(|h| !h.trim().is_empty())
            .unwrap_or_else(|| client_id.clone());
        let key = format!("{client_id}::{}", sample.topic);

        let tracked = self
            .entries
            .entry(key.clone())
            .or_insert_with(|| TrackedTopic {
                snapshot: TopicSnapshot {
                    key,
                    client_id: client_id.clone(),
                    hostname: hostname.clone(),
                    topic: sample.topic.clone(),
                    transport: sample.transport,
                    format: sample.format,
                    schema: sample.schema.clone(),
                    sample_count: 0,
                    rate_hz: 0.0,
                    timestamp_text: String::new(),
                    payload_pretty: String::new(),
                },
                window_ms: VecDeque::with_capacity(32),
            });

        tracked.snapshot.hostname = hostname;
        if sample.transport.is_some() {
            tracked.snapshot.transport = sample.transport;
        }
        if sample.format.is_some() {
            tracked.snapshot.format = sample.format;
        }
        if sample.schema.is_some() {
            tracked.snapshot.schema = sample.schema.clone();
        }
        tracked.snapshot.sample_count += 1;
        tracked.snapshot.timestamp_text = timestamp_text;
        if format_payload {
            tracked.snapshot.payload_pretty = serde_json::to_string_pretty(&sample.payload)
                .unwrap_or_else(|_| sample.payload.to_string());
        }
        tracked.window_ms.push_back(now_ms);

        while tracked.window_ms.len() > self.max_rate_samples {
            tracked.window_ms.pop_front();
        }
        while let Some(&front) = tracked.window_ms.front() {
            if now_ms - front > self.rate_window_ms {
                tracked.window_ms.pop_front();
            } else {
                break;
            }
        }

        tracked.snapshot.rate_hz = if tracked.window_ms.len() >= 2 {
            let span_ms = now_ms - *tracked.window_ms.front().unwrap_or(&now_ms);
            if span_ms > 0.0 {
                ((tracked.window_ms.len() - 1) as f64) * 1000.0 / span_ms
            } else {
                0.0
            }
        } else {
            0.0
        };

        &tracked.snapshot
    }

    pub fn get(&self, key: &str) -> Option<&TopicSnapshot> {
        self.entries.get(key).map(|tracked| &tracked.snapshot)
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn filter_keys(&self, filter: &TopicFilter) -> Vec<String> {
        let needle = filter.normalized_query();
        self.entries
            .values()
            .filter(|tracked| filter.matches_with_needle(&tracked.snapshot, &needle))
            .map(|tracked| tracked.snapshot.key.clone())
            .collect()
    }
}
