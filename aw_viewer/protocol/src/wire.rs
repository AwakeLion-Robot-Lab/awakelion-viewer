use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

use crate::log_record::{
    LogLevel, LogRecord, LogTimestamp, first_present, normalize_log_record, optional_string,
    parse_timestamp,
};
use crate::runtime::{RuntimeCommand, RuntimeStateSnapshot};

#[derive(Debug, Error)]
pub enum ProtocolError {
    #[error("json codec error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("msgpack decode error: {0}")]
    MsgPackDecode(#[from] rmp_serde::decode::Error),
    #[error("msgpack encode error: {0}")]
    MsgPackEncode(#[from] rmp_serde::encode::Error),
    #[error("expected JSON object for {0}")]
    ExpectedObject(&'static str),
    #[error("invalid field '{field}': {reason}")]
    InvalidField { field: &'static str, reason: String },
    #[error("unknown frame kind '{0}'")]
    UnknownKind(String),
    #[error("unsupported websocket url: {0}")]
    InvalidWsUrl(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClientRole {
    Producer,
    Viewer,
    Legacy,
}

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum TransportKind {
    #[default]
    WebSocket,
    Zenoh,
    Udp,
    Tcp,
}

impl TransportKind {
    pub fn short_label(self) -> &'static str {
        match self {
            Self::WebSocket => "WS",
            Self::Zenoh => "ZENOH",
            Self::Udp => "UDP",
            Self::Tcp => "TCP",
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::WebSocket => "ws",
            Self::Zenoh => "zenoh",
            Self::Udp => "udp",
            Self::Tcp => "tcp",
        }
    }

    pub fn css_class(self) -> &'static str {
        self.as_str()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PayloadFormat {
    Json,
    MsgPack,
    Protobuf,
    #[serde(rename = "flatbuffers")]
    FlatBuffers,
    Text,
    Binary,
}

impl PayloadFormat {
    pub fn short_label(self) -> &'static str {
        match self {
            Self::Json => "JSON",
            Self::MsgPack => "MP",
            Self::Protobuf => "PB",
            Self::FlatBuffers => "FB",
            Self::Text => "TXT",
            Self::Binary => "BIN",
        }
    }

    pub fn css_class(self) -> &'static str {
        match self {
            Self::Protobuf => "pb",
            Self::FlatBuffers => "fb",
            _ => "bin",
        }
    }

    pub fn is_schema(self) -> bool {
        matches!(self, Self::Protobuf | Self::FlatBuffers)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientInfo {
    pub client_id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hostname: Option<String>,
    #[serde(default)]
    pub transport: TransportKind,
    pub role: ClientRole,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote_addr: Option<String>,
    pub connected_at_ms: i64,
    #[serde(default)]
    pub topics: Vec<String>,
    #[serde(default)]
    pub formats: Vec<PayloadFormat>,
}

impl ClientInfo {
    pub fn display_host(&self) -> &str {
        self.hostname
            .as_deref()
            .map(str::trim)
            .filter(|h| !h.is_empty())
            .unwrap_or(&self.name)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostDeviceSummary {
    pub hostname: String,
    pub client_count: usize,
    pub topic_count: usize,
    pub transports: Vec<TransportKind>,
    pub formats: Vec<PayloadFormat>,
}

impl HostDeviceSummary {
    pub fn protocol_badges(&self) -> Vec<(&'static str, &'static str)> {
        let mut badges: Vec<(&'static str, &'static str)> = self
            .transports
            .iter()
            .map(|transport| (transport.short_label(), transport.css_class()))
            .collect();
        if badges.is_empty() {
            badges.push((
                TransportKind::WebSocket.short_label(),
                TransportKind::WebSocket.css_class(),
            ));
        }
        for format in self.formats.iter().copied().filter(|fmt| fmt.is_schema()) {
            badges.push((format.short_label(), format.css_class()));
        }
        badges
    }

    pub fn primary_transport_class(&self) -> &'static str {
        if self.transports.len() > 1 {
            "multi"
        } else {
            self.transports
                .first()
                .copied()
                .unwrap_or(TransportKind::WebSocket)
                .css_class()
        }
    }

    pub fn metric_badge(&self) -> String {
        if self.topic_count > 0 {
            format!("{}t", self.topic_count)
        } else {
            format!("{}c", self.client_count)
        }
    }
}

pub fn summarize_host_devices(clients: &[ClientInfo]) -> Vec<HostDeviceSummary> {
    struct Acc {
        client_count: usize,
        topics: BTreeSet<String>,
        transports: BTreeSet<TransportKind>,
        formats: BTreeSet<PayloadFormat>,
    }

    let mut grouped: BTreeMap<String, Acc> = BTreeMap::new();
    for client in clients {
        let host = client.display_host().to_string();
        let acc = grouped.entry(host).or_insert_with(|| Acc {
            client_count: 0,
            topics: BTreeSet::new(),
            transports: BTreeSet::new(),
            formats: BTreeSet::new(),
        });
        acc.client_count += 1;
        acc.transports.insert(client.transport);
        for topic in &client.topics {
            acc.topics.insert(topic.clone());
        }
        for format in &client.formats {
            acc.formats.insert(*format);
        }
    }

    grouped
        .into_iter()
        .map(|(hostname, acc)| HostDeviceSummary {
            hostname,
            client_count: acc.client_count,
            topic_count: acc.topics.len(),
            transports: acc.transports.into_iter().collect(),
            formats: acc.formats.into_iter().collect(),
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TopicSample {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hostname: Option<String>,
    pub topic: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transport: Option<TransportKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<PayloadFormat>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<LogTimestamp>,
    pub payload: Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ControlCommand {
    pub command: String,
    pub level: LogLevel,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
}

impl ControlCommand {
    pub fn set_level(
        level: impl AsRef<str>,
        target: Option<String>,
    ) -> Result<Self, ProtocolError> {
        let normalized = LogLevel::parse(level.as_ref())?;
        let target = target
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        Ok(Self {
            command: "SET_LEVEL".to_string(),
            level: normalized,
            target,
        })
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Subscription {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_ids: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub topics: Option<Vec<String>>,
}

impl Subscription {
    pub fn matches_client(&self, client_id: &str) -> bool {
        match &self.client_ids {
            None => true,
            Some(ids) => ids.iter().any(|id| id == client_id),
        }
    }

    pub fn matches_topic(&self, topic: &str) -> bool {
        match &self.topics {
            None => true,
            Some(topics) => topics.iter().any(|t| t == topic),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum WireFrame {
    Hello {
        role: ClientRole,
        #[serde(skip_serializing_if = "Option::is_none")]
        client_id: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hostname: Option<String>,
        #[serde(default)]
        topics: Vec<String>,
    },
    ClientDirectory {
        clients: Vec<ClientInfo>,
    },
    Log(LogRecord),
    Topic(TopicSample),
    Control(ControlCommand),
    Subscribe(Subscription),
    RuntimeConfig {
        state: Box<RuntimeStateSnapshot>,
    },
    RuntimeCommand {
        command: RuntimeCommand,
    },
}

fn parse_control_object(value: &Value) -> Result<ControlCommand, ProtocolError> {
    let map = value
        .as_object()
        .ok_or(ProtocolError::ExpectedObject("control command"))?;

    let command = map
        .get("command")
        .and_then(Value::as_str)
        .ok_or(ProtocolError::InvalidField {
            field: "command",
            reason: "command must be a string".to_string(),
        })?
        .trim()
        .to_ascii_uppercase();

    if command != "SET_LEVEL" {
        return Err(ProtocolError::InvalidField {
            field: "command",
            reason: format!("unsupported command '{command}'"),
        });
    }

    let raw_level =
        map.get("level")
            .and_then(Value::as_str)
            .ok_or(ProtocolError::InvalidField {
                field: "level",
                reason: "level must be a string".to_string(),
            })?;
    let level = LogLevel::parse(raw_level)?;
    let target = optional_string(map.get("target"), "target", false, true)?;

    Ok(ControlCommand {
        command,
        level,
        target,
    })
}

fn parse_topic_object(value: &Value) -> Result<TopicSample, ProtocolError> {
    let map = value
        .as_object()
        .ok_or(ProtocolError::ExpectedObject("topic sample"))?;

    let topic = map
        .get("topic")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or(ProtocolError::InvalidField {
            field: "topic",
            reason: "topic must be a non-empty string".to_string(),
        })?
        .to_string();

    let client_id = optional_string(
        first_present(map, &["client_id", "logger", "node"]),
        "client_id",
        false,
        true,
    )?;
    let hostname = optional_string(
        first_present(map, &["hostname", "host"]),
        "hostname",
        false,
        true,
    )?;
    let timestamp = parse_timestamp(first_present(map, &["timestamp", "ts", "time"]))?;
    let transport = map
        .get("transport")
        .filter(|v| !v.is_null())
        .map(|v| serde_json::from_value::<TransportKind>(v.clone()))
        .transpose()?;
    let format = map
        .get("format")
        .filter(|v| !v.is_null())
        .map(|v| serde_json::from_value::<PayloadFormat>(v.clone()))
        .transpose()?;
    let schema = optional_string(map.get("schema"), "schema", false, true)?;
    let payload = map
        .get("payload")
        .cloned()
        .ok_or(ProtocolError::InvalidField {
            field: "payload",
            reason: "payload is required".to_string(),
        })?;

    Ok(TopicSample {
        client_id,
        hostname,
        topic,
        transport,
        format,
        schema,
        timestamp,
        payload,
    })
}

pub fn decode_value(value: &Value) -> Result<WireFrame, ProtocolError> {
    let map = value
        .as_object()
        .ok_or(ProtocolError::ExpectedObject("wire frame"))?;

    if let Some(kind_value) = map.get("kind") {
        let kind = kind_value.as_str().ok_or(ProtocolError::InvalidField {
            field: "kind",
            reason: "kind must be a string".to_string(),
        })?;
        return match kind {
            "hello" | "client_directory" | "subscribe" | "runtime_config" | "runtime_command" => {
                Ok(serde_json::from_value(value.clone())?)
            }
            "log" => Ok(WireFrame::Log(normalize_log_record(value)?)),
            "topic" => Ok(WireFrame::Topic(parse_topic_object(value)?)),
            "control" => Ok(WireFrame::Control(parse_control_object(value)?)),
            other => Err(ProtocolError::UnknownKind(other.to_string())),
        };
    }

    if map.contains_key("command") {
        return Ok(WireFrame::Control(parse_control_object(value)?));
    }

    if map.contains_key("topic") && map.contains_key("payload") {
        return Ok(WireFrame::Topic(parse_topic_object(value)?));
    }

    Ok(WireFrame::Log(normalize_log_record(value)?))
}

pub fn decode_text(input: &str) -> Result<WireFrame, ProtocolError> {
    let value: Value = serde_json::from_str(input)?;
    decode_value(&value)
}

pub fn decode_binary(input: &[u8]) -> Result<WireFrame, ProtocolError> {
    let value: Value = rmp_serde::from_slice(input)?;
    decode_value(&value)
}

pub fn encode_text(frame: &WireFrame) -> Result<String, ProtocolError> {
    Ok(serde_json::to_string(frame)?)
}

pub fn encode_binary(frame: &WireFrame) -> Result<Vec<u8>, ProtocolError> {
    Ok(rmp_serde::to_vec_named(frame)?)
}
