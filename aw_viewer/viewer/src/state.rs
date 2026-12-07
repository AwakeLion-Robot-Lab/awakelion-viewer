use std::collections::{BTreeMap, BTreeSet};

use awakelion_protocol::{
    ClientInfo, HostDeviceSummary, LogFilter, LogRecord, LogRingBuffer, LogTimestamp,
    RuntimeStateSnapshot, SequencedLog, TopicFilter, TopicSample, TopicSnapshot, TopicTracker,
    VirtualWindow, format_timestamp_utc, summarize_host_devices,
};
use leptos::prelude::*;
use wasm_bindgen::JsValue;

use crate::i18n::{Locale, Theme};

pub const MAX_LOGS: usize = 2000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceTransition {
    CameOnline,
    WentOffline,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackedHostDevice {
    pub summary: HostDeviceSummary,
    pub online: bool,
    pub transition: Option<DeviceTransition>,
    pub transition_seq: u64,
}

#[derive(Debug, Clone, Default)]
pub struct HostDeviceRegistry {
    devices: BTreeMap<String, TrackedHostDevice>,
    next_seq: u64,
}

impl HostDeviceRegistry {
    pub fn sync_online(&mut self, clients: &[ClientInfo]) {
        let summaries = summarize_host_devices(clients);
        let mut online_hosts = BTreeSet::new();

        for summary in summaries {
            let hostname = summary.hostname.clone();
            online_hosts.insert(hostname.clone());

            match self.devices.get_mut(&hostname) {
                Some(existing) => {
                    if !existing.online {
                        self.next_seq += 1;
                        existing.online = true;
                        existing.transition = Some(DeviceTransition::CameOnline);
                        existing.transition_seq = self.next_seq;
                    }
                    existing.summary = summary;
                }
                None => {
                    self.devices.insert(
                        hostname,
                        TrackedHostDevice {
                            summary,
                            online: true,
                            transition: None,
                            transition_seq: 0,
                        },
                    );
                }
            }
        }

        for (hostname, existing) in &mut self.devices {
            if !online_hosts.contains(hostname) && existing.online {
                self.next_seq += 1;
                existing.online = false;
                existing.transition = Some(DeviceTransition::WentOffline);
                existing.transition_seq = self.next_seq;
            }
        }
    }

    pub fn mark_all_offline(&mut self) {
        for existing in self.devices.values_mut() {
            if existing.online {
                self.next_seq += 1;
                existing.online = false;
                existing.transition = Some(DeviceTransition::WentOffline);
                existing.transition_seq = self.next_seq;
            }
        }
    }

    pub fn online_devices(&self) -> Vec<TrackedHostDevice> {
        self.devices
            .values()
            .filter(|device| device.online)
            .cloned()
            .collect()
    }

    pub fn offline_devices(&self) -> Vec<TrackedHostDevice> {
        self.devices
            .values()
            .filter(|device| !device.online)
            .cloned()
            .collect()
    }

    pub fn total_count(&self) -> usize {
        self.devices.len()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionStatus {
    Disconnected,
    Connecting,
    Connected,
}

impl ConnectionStatus {
    pub fn label(self, locale: Locale) -> &'static str {
        match self {
            Self::Connected => locale.pick("Online", "在线"),
            Self::Connecting => locale.pick("Connecting", "连接中"),
            Self::Disconnected => locale.pick("Offline", "离线"),
        }
    }

    pub fn css_class(self) -> &'static str {
        match self {
            Self::Connected => "connected",
            Self::Connecting => "connecting",
            Self::Disconnected => "disconnected",
        }
    }
}

#[derive(Clone, Copy)]
pub struct ViewerState {
    pub connection_status: RwSignal<ConnectionStatus>,
    pub clients: RwSignal<Vec<ClientInfo>>,
    pub host_registry: RwSignal<HostDeviceRegistry>,
    pub selected_client: RwSignal<Option<String>>,
    pub selected_host: RwSignal<Option<String>>,
    pub logs: RwSignal<LogRingBuffer>,
    pub topics: RwSignal<TopicTracker>,
    pub topics_paused: RwSignal<bool>,
    pub runtime: RwSignal<RuntimeStateSnapshot>,
    pub protocol_panel_open: RwSignal<bool>,
    pub locale: RwSignal<Locale>,
    pub theme: RwSignal<Theme>,
}

impl ViewerState {
    pub fn new() -> Self {
        let initial_locale = Locale::load_initial();
        let initial_theme = Theme::load_initial();
        initial_locale.apply();
        initial_theme.apply();
        Self {
            connection_status: RwSignal::new(ConnectionStatus::Disconnected),
            clients: RwSignal::new(Vec::new()),
            host_registry: RwSignal::new(HostDeviceRegistry::default()),
            selected_client: RwSignal::new(None),
            selected_host: RwSignal::new(None),
            logs: RwSignal::new(LogRingBuffer::new(MAX_LOGS)),
            topics: RwSignal::new(TopicTracker::default()),
            topics_paused: RwSignal::new(false),
            runtime: RwSignal::new(RuntimeStateSnapshot::default()),
            protocol_panel_open: RwSignal::new(false),
            locale: RwSignal::new(initial_locale),
            theme: RwSignal::new(initial_theme),
        }
    }

    pub fn toggle_locale(&self) {
        let next = self.locale.get_untracked().toggle();
        next.apply_and_persist();
        self.locale.set(next);
    }

    pub fn toggle_theme(&self) {
        let next = self.theme.get_untracked().toggle();
        next.apply_and_persist();
        self.theme.set(next);
    }

    pub fn push_logs_batch(&self, records: Vec<LogRecord>) {
        if records.is_empty() {
            return;
        }
        self.logs.update(|buffer| {
            buffer.push_batch(records);
        });
    }

    pub fn push_topics_batch(&self, samples: Vec<(TopicSample, f64)>) {
        if self.topics_paused.get_untracked() || samples.is_empty() {
            return;
        }

        let prepared: Vec<(TopicSample, f64, String)> = samples
            .into_iter()
            .map(|(sample, now_ms)| {
                let timestamp_text = sample
                    .timestamp
                    .as_ref()
                    .map(format_timestamp_local)
                    .unwrap_or_else(|| format_unix_millis_local(now_ms));
                (sample, now_ms, timestamp_text)
            })
            .collect();

        self.topics.update(|tracker| {
            tracker.record_batch(&prepared);
        });
    }

    pub fn update_clients(&self, clients: Vec<ClientInfo>) {
        if let Some(current) = self.selected_client.get_untracked() {
            let still_online = clients.iter().any(|c| c.client_id == current);
            if !still_online {
                self.selected_client.set(None);
            }
        }
        self.host_registry
            .update(|registry| registry.sync_online(&clients));
        self.clients.set(clients);
    }

    pub fn mark_all_offline(&self) {
        self.clients.set(Vec::new());
        self.selected_client.set(None);
        self.host_registry
            .update(HostDeviceRegistry::mark_all_offline);
    }

    pub fn online_host_devices(&self) -> Vec<TrackedHostDevice> {
        self.host_registry.with(HostDeviceRegistry::online_devices)
    }

    pub fn offline_host_devices(&self) -> Vec<TrackedHostDevice> {
        self.host_registry.with(HostDeviceRegistry::offline_devices)
    }

    pub fn total_host_device_count(&self) -> usize {
        self.host_registry.with(HostDeviceRegistry::total_count)
    }

    pub fn clear_logs(&self) {
        self.logs.update(LogRingBuffer::clear);
    }

    pub fn clear_topics(&self) {
        self.topics.update(TopicTracker::clear);
    }

    pub fn visible_log_window(
        &self,
        filter: &LogFilter,
        scroll_top_px: f64,
        viewport_height_px: f64,
        row_height_px: f64,
        overscan_rows: usize,
    ) -> (usize, VirtualWindow, Vec<SequencedLog>) {
        self.logs.with(|buffer| {
            buffer.filter_window(
                filter,
                scroll_top_px,
                viewport_height_px,
                row_height_px,
                overscan_rows,
            )
        })
    }

    pub fn filtered_topic_keys(&self, filter: &TopicFilter) -> Vec<String> {
        self.topics.with(|tracker| tracker.filter_keys(filter))
    }

    pub fn topic_snapshot(&self, key: &str) -> Option<TopicSnapshot> {
        self.topics.with(|tracker| tracker.get(key).cloned())
    }
}

pub fn format_timestamp_local(timestamp: &LogTimestamp) -> String {
    match timestamp {
        LogTimestamp::Text(text) => text.clone(),
        _ => match timestamp.to_unix_millis() {
            Some(ms) => format_unix_millis_local(ms as f64),
            None => format_timestamp_utc(timestamp),
        },
    }
}

pub fn format_unix_millis_local(millis: f64) -> String {
    let date = js_sys::Date::new(&JsValue::from_f64(millis));
    if date.get_time().is_nan() {
        return String::new();
    }
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}",
        date.get_full_year(),
        date.get_month() + 1,
        date.get_date(),
        date.get_hours(),
        date.get_minutes(),
        date.get_seconds(),
        date.get_milliseconds()
    )
}
