use std::collections::{BTreeMap, VecDeque};

use crate::wire::{TopicSample, TransportKind};

const DEFAULT_RATE_WINDOW_MS: f64 = 5000.0;
const DEFAULT_MAX_RATE_SAMPLES: usize = 128;

#[derive(Debug, Clone, PartialEq)]
pub struct TopicSnapshot {
    pub key: String,
    pub client_id: String,
    pub hostname: String,
    pub topic: String,
    pub transport: Option<TransportKind>,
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

        let needle = self.query.trim().to_ascii_lowercase();
        if needle.is_empty() {
            return true;
        }

        entry.topic.to_ascii_lowercase().contains(&needle)
            || entry.client_id.to_ascii_lowercase().contains(&needle)
            || entry.hostname.to_ascii_lowercase().contains(&needle)
            || entry
                .schema
                .as_deref()
                .is_some_and(|s| s.to_ascii_lowercase().contains(&needle))
            || entry
                .transport
                .is_some_and(|t| t.short_label().to_ascii_lowercase().contains(&needle))
            || entry.payload_pretty.to_ascii_lowercase().contains(&needle)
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
        let payload_pretty = serde_json::to_string_pretty(&sample.payload)
            .unwrap_or_else(|_| sample.payload.to_string());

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
        if sample.schema.is_some() {
            tracked.snapshot.schema = sample.schema.clone();
        }
        tracked.snapshot.sample_count += 1;
        tracked.snapshot.timestamp_text = timestamp_text;
        tracked.snapshot.payload_pretty = payload_pretty;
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
        self.entries
            .values()
            .filter(|tracked| filter.matches(&tracked.snapshot))
            .map(|tracked| tracked.snapshot.key.clone())
            .collect()
    }
}
