use awakelion_protocol::{
    ClientInfo, HostDeviceSummary, LogFilter, LogRecord, LogRingBuffer, LogTimestamp,
    RuntimeStateSnapshot, SequencedLog, TopicFilter, TopicSample, TopicSnapshot, TopicTracker,
    format_timestamp_utc, summarize_host_devices,
};
use leptos::prelude::*;
use wasm_bindgen::JsValue;

use crate::i18n::{Locale, Theme};

pub const MAX_LOGS: usize = 2000;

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

    pub fn push_log(&self, record: LogRecord) {
        self.logs.update(|buffer| {
            buffer.push(record);
        });
    }

    pub fn push_topic(&self, sample: TopicSample) {
        if self.topics_paused.get_untracked() {
            return;
        }

        let now_ms = js_sys::Date::now();
        let timestamp_text = sample
            .timestamp
            .as_ref()
            .map(format_timestamp_local)
            .unwrap_or_else(|| format_unix_millis_local(now_ms));

        self.topics.update(|tracker| {
            tracker.record(&sample, now_ms, timestamp_text);
        });
    }

    pub fn update_clients(&self, clients: Vec<ClientInfo>) {
        if let Some(current) = self.selected_client.get_untracked() {
            let still_online = clients.iter().any(|c| c.client_id == current);
            if !still_online {
                self.selected_client.set(None);
            }
        }
        if let Some(host) = self.selected_host.get_untracked() {
            let host_online = clients.iter().any(|c| c.display_host() == host);
            if !host_online {
                self.selected_host.set(None);
            }
        }
        self.clients.set(clients);
    }

    pub fn host_devices(&self) -> Vec<HostDeviceSummary> {
        self.clients.with(|list| summarize_host_devices(list))
    }

    pub fn clear_logs(&self) {
        self.logs.update(LogRingBuffer::clear);
    }

    pub fn clear_topics(&self) {
        self.topics.update(TopicTracker::clear);
    }

    pub fn filtered_logs(&self, filter: &LogFilter) -> Vec<SequencedLog> {
        self.logs.with(|buffer| buffer.filter(filter))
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
