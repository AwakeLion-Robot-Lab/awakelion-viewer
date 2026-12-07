use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

use awakelion_protocol::{
    ClientRole, LogRecord, LogTimestamp, PayloadEncoding, PayloadFormat, StreamStateKind,
    TopicSample, TransportKind, WireFrame, decode_value, extract_hostname_with_prefix,
    resolve_host_candidate,
};
use serde_json::Value;

use crate::decoder::{DecodedPayload, DecoderRegistry};
use crate::hub::{Hub, SessionGuard, SessionIngress, SessionOpenParams};

const RX_NOTIFY_INTERVAL_MS: u64 = 500;

pub type StatusCallback = Arc<dyn Fn() + Send + Sync>;

#[derive(Debug)]
pub struct StreamMetrics {
    rx_packets: AtomicU64,
    rx_bytes: AtomicU64,
    last_notify_ms: AtomicU64,
    state: RwLock<StreamStateKind>,
    endpoint: RwLock<String>,
    error: RwLock<Option<String>>,
}

impl StreamMetrics {
    pub fn new(initial_state: StreamStateKind, endpoint: String) -> Self {
        Self {
            rx_packets: AtomicU64::new(0),
            rx_bytes: AtomicU64::new(0),
            last_notify_ms: AtomicU64::new(0),
            state: RwLock::new(initial_state),
            endpoint: RwLock::new(endpoint),
            error: RwLock::new(None),
        }
    }

    pub fn record_rx(&self, bytes: usize) {
        self.rx_packets.fetch_add(1, Ordering::Relaxed);
        self.rx_bytes.fetch_add(bytes as u64, Ordering::Relaxed);
    }

    /// Invokes `on_change` at most once per [`RX_NOTIFY_INTERVAL_MS`] so Active Streams stats stay live.
    pub fn maybe_notify_rx(&self, on_change: &Option<StatusCallback>) {
        let Some(cb) = on_change else {
            return;
        };
        let now_ms = unix_now_ms();
        let prev = self.last_notify_ms.load(Ordering::Relaxed);
        if now_ms.saturating_sub(prev) >= RX_NOTIFY_INTERVAL_MS
            && self
                .last_notify_ms
                .compare_exchange(prev, now_ms, Ordering::Relaxed, Ordering::Relaxed)
                .is_ok()
        {
            cb();
        }
    }

    pub fn set_state(&self, state: StreamStateKind, error: Option<String>) {
        *self.state.write().expect("stream state lock") = state;
        *self.error.write().expect("stream error lock") = error;
    }

    pub fn set_endpoint(&self, endpoint: String) {
        *self.endpoint.write().expect("stream endpoint lock") = endpoint;
    }

    pub fn snapshot(&self) -> (StreamStateKind, String, u64, u64, Option<String>) {
        (
            *self.state.read().expect("stream state lock"),
            self.endpoint.read().expect("stream endpoint lock").clone(),
            self.rx_packets.load(Ordering::Relaxed),
            self.rx_bytes.load(Ordering::Relaxed),
            self.error.read().expect("stream error lock").clone(),
        )
    }
}

fn unix_now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub(crate) fn now_timestamp() -> LogTimestamp {
    LogTimestamp::Integer(unix_now_ms() as i64)
}

#[derive(Debug, Clone)]
pub(crate) struct SampleContext<'a> {
    pub transport: TransportKind,
    pub stream_id: &'a str,
    pub topic: &'a str,
    pub host_prefix: &'a str,
    pub attachment: Option<&'a [u8]>,
    pub peer_addr: Option<SocketAddr>,
    pub transport_timestamp: Option<LogTimestamp>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum InboundEvent {
    Log {
        hostname: String,
        format: PayloadFormat,
        record: LogRecord,
    },
    Topic {
        hostname: String,
        format: PayloadFormat,
        sample: TopicSample,
    },
}

pub(crate) struct RawInbound<'a> {
    pub topic: &'a str,
    pub payload: &'a [u8],
    pub raw_byte_len: usize,
    pub encoding_hint: &'a str,
    pub preferred: PayloadEncoding,
    pub attachment: Option<&'a [u8]>,
    pub peer_addr: Option<SocketAddr>,
    pub transport_timestamp: Option<LogTimestamp>,
}

pub(crate) struct StreamIngestorConfig {
    pub hub: Arc<Hub>,
    pub stream_id: String,
    pub transport: TransportKind,
    pub decoder: Arc<DecoderRegistry>,
    pub global_host_prefix: Arc<RwLock<String>>,
    pub prefix_override: Option<String>,
    pub metrics: Arc<StreamMetrics>,
    pub on_status_change: Option<StatusCallback>,
}

pub(crate) struct StreamIngestor {
    stream_id: String,
    transport: TransportKind,
    decoder: Arc<DecoderRegistry>,
    global_host_prefix: Arc<RwLock<String>>,
    prefix_override: Option<String>,
    metrics: Arc<StreamMetrics>,
    on_status_change: Option<StatusCallback>,
    sessions: StreamSessionPool,
}

impl StreamIngestor {
    pub fn new(cfg: StreamIngestorConfig) -> Self {
        let sessions = StreamSessionPool::new(cfg.hub, cfg.stream_id.clone(), cfg.transport);
        Self {
            stream_id: cfg.stream_id,
            transport: cfg.transport,
            decoder: cfg.decoder,
            global_host_prefix: cfg.global_host_prefix,
            prefix_override: cfg.prefix_override,
            metrics: cfg.metrics,
            on_status_change: cfg.on_status_change,
            sessions,
        }
    }

    pub fn contains_host(&self, host: &str) -> bool {
        self.sessions.contains_host(host)
    }

    pub fn hosts(&self) -> impl Iterator<Item = &String> {
        self.sessions.hosts()
    }

    pub fn ingest_raw(&mut self, sample: RawInbound<'_>) {
        self.metrics.record_rx(sample.raw_byte_len);
        let host_prefix = self.prefix_override.clone().unwrap_or_else(|| {
            self.global_host_prefix
                .read()
                .expect("host prefix lock")
                .clone()
        });
        self.sessions.sync_host_prefix(&host_prefix);

        let decoded = self.decoder.decode_payload(
            sample.topic,
            sample.payload,
            sample.encoding_hint,
            sample.preferred,
        );
        let event = classify_decoded_sample(
            SampleContext {
                transport: self.transport,
                stream_id: &self.stream_id,
                topic: sample.topic,
                host_prefix: &host_prefix,
                attachment: sample.attachment,
                peer_addr: sample.peer_addr,
                transport_timestamp: sample.transport_timestamp,
            },
            decoded,
        );
        self.sessions.ingest(event, sample.peer_addr);
        self.metrics.maybe_notify_rx(&self.on_status_change);
    }
}

pub(crate) fn ingest_ws_binary(
    ingress: &SessionIngress,
    decoder: &DecoderRegistry,
    host_prefix: &str,
    topic: &str,
    bytes: &[u8],
    preferred: PayloadEncoding,
    remote_addr: Option<SocketAddr>,
) {
    let decoded = decoder.decode_payload(topic, bytes, preferred.as_str(), preferred);
    let event = classify_decoded_sample(
        SampleContext {
            transport: TransportKind::WebSocket,
            stream_id: "ws",
            topic,
            host_prefix,
            attachment: None,
            peer_addr: remote_addr,
            transport_timestamp: Some(now_timestamp()),
        },
        decoded,
    );
    match event {
        InboundEvent::Log { format, record, .. } => {
            ingress.record_format(format);
            ingress.ingest_log(record);
        }
        InboundEvent::Topic { format, sample, .. } => {
            ingress.record_format(format);
            ingress.ingest_topic(sample);
        }
    }
}

fn attachment_hostname(attachment: Option<&[u8]>) -> Option<String> {
    let bytes = attachment?;
    if let Ok(Value::Object(map)) = serde_json::from_slice::<Value>(bytes) {
        for key in ["hostname", "host", "node"] {
            if let Some(found) = map
                .get(key)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                return Some(found.to_string());
            }
        }
    }

    let text = std::str::from_utf8(bytes).ok()?.trim();
    if text.is_empty() {
        return None;
    }
    for part in text.split([',', ';', '\n']) {
        let trimmed = part.trim();
        for prefix in ["hostname=", "host=", "node="] {
            if let Some(value) = trimmed.strip_prefix(prefix) {
                let host = value.trim();
                if !host.is_empty() {
                    return Some(host.to_string());
                }
            }
        }
    }
    if !text.contains('=') && !text.contains(' ') && text.len() <= 64 {
        return Some(text.to_string());
    }
    None
}

fn infer_hostname(
    topic_or_key: &str,
    payload: &Value,
    host_prefix: &str,
    attachment: Option<&[u8]>,
    peer_addr: Option<SocketAddr>,
    transport: TransportKind,
) -> String {
    if let Some(map) = payload.as_object() {
        for key in ["hostname", "host"] {
            if let Some(host) = map
                .get(key)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                return resolve_host_candidate(host, host_prefix);
            }
        }
    }

    if let Some(host) = attachment_hostname(attachment) {
        return resolve_host_candidate(&host, host_prefix);
    }

    if let Some(host) = extract_hostname_with_prefix(topic_or_key, host_prefix) {
        return host;
    }

    if let Some(map) = payload.as_object() {
        for key in ["client_id", "logger", "node"] {
            if let Some(host) = map
                .get(key)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                return resolve_host_candidate(host, host_prefix);
            }
        }
    }

    if let Some(addr) = peer_addr {
        return addr.ip().to_string();
    }

    transport.css_class().to_string()
}

fn is_log_topic(topic: &str) -> bool {
    let trimmed = topic.trim_matches('/');
    trimmed == "log"
        || trimmed == "logs"
        || trimmed.ends_with("/log")
        || trimmed.ends_with("/logs")
        || trimmed.contains("/logs/")
}

pub(crate) fn classify_decoded_sample(
    ctx: SampleContext<'_>,
    decoded: DecodedPayload,
) -> InboundEvent {
    let mut effective_topic = ctx.topic.to_string();
    let mut effective_payload = decoded.value;
    let mut effective_ts = decoded.embedded_timestamp.or(ctx.transport_timestamp);
    let mut envelope_hostname: Option<String> = None;

    if let Some(map) = effective_payload.as_object()
        && map.contains_key("topic")
        && map.contains_key("payload")
        && let Ok(WireFrame::Topic(env)) = decode_value(&effective_payload)
    {
        effective_topic = env.topic;
        effective_payload = env.payload;
        if env.timestamp.is_some() {
            effective_ts = env.timestamp;
        }
        envelope_hostname = env.hostname;
    }

    let hostname = envelope_hostname
        .map(|h| resolve_host_candidate(&h, ctx.host_prefix))
        .filter(|h| !h.is_empty())
        .unwrap_or_else(|| {
            infer_hostname(
                &effective_topic,
                &effective_payload,
                ctx.host_prefix,
                ctx.attachment,
                ctx.peer_addr,
                ctx.transport,
            )
        });
    let client_id = format!("{}:{hostname}", ctx.stream_id);

    let schema_is_log = decoded
        .schema
        .as_deref()
        .is_some_and(|s| s == "Log" || s.ends_with(".Log"));

    if let Some(map) = effective_payload.as_object() {
        let explicit_log_kind = map.get("kind").and_then(Value::as_str) == Some("log");
        let has_msg = map.contains_key("msg") || map.contains_key("message");
        let has_level =
            map.contains_key("level") || map.contains_key("lvl") || map.contains_key("severity");
        let looks_like_log = is_log_topic(&effective_topic)
            || explicit_log_kind
            || schema_is_log
            || (has_msg && has_level);
        if looks_like_log && let Ok(WireFrame::Log(mut record)) = decode_value(&effective_payload) {
            record.client_id = Some(client_id);
            record.hostname = Some(hostname.clone());
            if record.timestamp.is_none() {
                record.timestamp = effective_ts;
            }
            return InboundEvent::Log {
                hostname,
                format: decoded.format,
                record,
            };
        }
    } else if is_log_topic(&effective_topic)
        && let Value::String(msg) = effective_payload
    {
        return InboundEvent::Log {
            hostname: hostname.clone(),
            format: decoded.format,
            record: LogRecord {
                client_id: Some(client_id),
                hostname: Some(hostname),
                timestamp: effective_ts,
                level: None,
                tid: None,
                file_name: None,
                function_name: None,
                line: None,
                msg,
            },
        };
    }

    InboundEvent::Topic {
        hostname: hostname.clone(),
        format: decoded.format,
        sample: TopicSample {
            client_id: Some(client_id),
            hostname: Some(hostname),
            topic: effective_topic,
            transport: Some(ctx.transport),
            schema: decoded.schema,
            timestamp: effective_ts,
            payload: effective_payload,
        },
    }
}

struct StreamSessionPool {
    hub: Arc<Hub>,
    stream_id: String,
    transport: TransportKind,
    active_prefix: Option<String>,
    guards: HashMap<String, SessionGuard>,
}

impl StreamSessionPool {
    fn new(hub: Arc<Hub>, stream_id: String, transport: TransportKind) -> Self {
        Self {
            hub,
            stream_id,
            transport,
            active_prefix: None,
            guards: HashMap::new(),
        }
    }

    /// Evicts stale per-hostname session guards when the effective host prefix changes live.
    fn sync_host_prefix(&mut self, current_prefix: &str) {
        if self.active_prefix.as_deref() != Some(current_prefix) {
            self.active_prefix = Some(current_prefix.to_string());
            if !self.guards.is_empty() {
                self.guards.clear();
            }
        }
    }

    fn contains_host(&self, host: &str) -> bool {
        self.guards.contains_key(host)
    }

    fn hosts(&self) -> impl Iterator<Item = &String> {
        self.guards.keys()
    }

    fn ingest(&mut self, event: InboundEvent, remote_addr: Option<SocketAddr>) {
        match event {
            InboundEvent::Log {
                hostname,
                format,
                record,
            } => {
                let guard = self.ensure_guard(&hostname, remote_addr);
                let ingress = guard.ingress();
                ingress.record_format(format);
                ingress.ingest_log(record);
            }
            InboundEvent::Topic {
                hostname,
                format,
                sample,
            } => {
                let guard = self.ensure_guard(&hostname, remote_addr);
                let ingress = guard.ingress();
                ingress.record_format(format);
                ingress.ingest_topic(sample);
            }
        }
    }

    fn ensure_guard(&mut self, hostname: &str, remote_addr: Option<SocketAddr>) -> &SessionGuard {
        if !self.guards.contains_key(hostname) {
            let opened = self.hub.open_session(SessionOpenParams {
                role: ClientRole::Producer,
                transport: self.transport,
                client_id: Some(format!("{}:{hostname}", self.stream_id)),
                name: Some(hostname.to_string()),
                hostname: Some(hostname.to_string()),
                remote_addr,
            });
            self.guards.insert(hostname.to_string(), opened.guard);
        }
        self.guards
            .get(hostname)
            .expect("session guard must exist after insert")
    }
}
