use serde::{Deserialize, Serialize};

use crate::host_prefix::DEFAULT_HOST_PREFIX;
use crate::wire::TransportKind;

fn default_true() -> bool {
    true
}

fn default_timestamp_field() -> String {
    "timestamp".to_string()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SocketKind {
    Udp,
    Tcp,
}

impl SocketKind {
    pub fn as_transport(self) -> TransportKind {
        match self {
            Self::Udp => TransportKind::Udp,
            Self::Tcp => TransportKind::Tcp,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Udp => "udp",
            Self::Tcp => "tcp",
        }
    }

    pub fn parse_str(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "tcp" => Self::Tcp,
            _ => Self::Udp,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PayloadEncoding {
    #[default]
    Auto,
    Json,
    MsgPack,
    Protobuf,
    #[serde(rename = "flatbuffers")]
    FlatBuffers,
    Text,
}

impl PayloadEncoding {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Json => "json",
            Self::MsgPack => "msgpack",
            Self::Protobuf => "protobuf",
            Self::FlatBuffers => "flatbuffers",
            Self::Text => "text",
        }
    }

    pub fn parse_str(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "json" => Self::Json,
            "msgpack" | "messagepack" => Self::MsgPack,
            "protobuf" | "proto" | "pb" => Self::Protobuf,
            "flatbuffers" | "flatbuffer" | "fbs" | "fb" => Self::FlatBuffers,
            "text" | "plain" => Self::Text,
            _ => Self::Auto,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SchemaKind {
    Protobuf,
    #[serde(rename = "flatbuffers")]
    FlatBuffers,
}

impl SchemaKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Protobuf => "protobuf",
            Self::FlatBuffers => "flatbuffers",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::Protobuf => "Protobuf",
            Self::FlatBuffers => "FlatBuffers",
        }
    }

    pub fn file_extension(self) -> &'static str {
        match self {
            Self::Protobuf => ".proto",
            Self::FlatBuffers => ".fbs",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SocketFraming {
    #[default]
    Auto,
    Datagram,
    Newline,
    LengthPrefixedU32,
    TopicPrefixU16,
    TopicPrefixNul,
}

impl SocketFraming {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Datagram => "datagram",
            Self::Newline => "newline",
            Self::LengthPrefixedU32 => "length_prefixed_u32",
            Self::TopicPrefixU16 => "topic_prefix_u16",
            Self::TopicPrefixNul => "topic_prefix_nul",
        }
    }

    pub fn parse_str(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "datagram" => Self::Datagram,
            "newline" => Self::Newline,
            "length_prefixed_u32" => Self::LengthPrefixedU32,
            "topic_prefix_u16" => Self::TopicPrefixU16,
            "topic_prefix_nul" => Self::TopicPrefixNul,
            _ => Self::Auto,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StreamStateKind {
    Starting,
    Active,
    #[default]
    Stopped,
    Error,
}

impl StreamStateKind {
    pub fn css_class(self) -> &'static str {
        match self {
            Self::Starting => "starting",
            Self::Active => "active",
            Self::Stopped => "stopped",
            Self::Error => "error",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZenohStreamConfig {
    pub enabled: bool,
    #[serde(default)]
    pub connect_endpoints: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_expr: Option<String>,
    #[serde(default = "default_true")]
    pub enable_multicast_scouting: bool,
}

impl Default for ZenohStreamConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            connect_endpoints: Vec::new(),
            key_expr: None,
            enable_multicast_scouting: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SocketStreamConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub kind: SocketKind,
    pub bind_addr: String,
    #[serde(default)]
    pub encoding: PayloadEncoding,
    #[serde(default)]
    pub framing: SocketFraming,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_topic: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_prefix: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StreamStatus {
    pub id: String,
    pub transport: TransportKind,
    pub state: StreamStateKind,
    pub endpoint: String,
    #[serde(default)]
    pub encoding: PayloadEncoding,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub framing: Option<SocketFraming>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_topic: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_prefix: Option<String>,
    #[serde(default)]
    pub rx_packets: u64,
    #[serde(default)]
    pub rx_bytes: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SchemaSourceFile {
    pub name: String,
    pub content: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TopicTypeBinding {
    pub topic_pattern: String,
    pub message_type: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SchemaConfigSnapshot {
    #[serde(default)]
    pub files: Vec<String>,
    #[serde(default)]
    pub sources: Vec<SchemaSourceFile>,
    #[serde(default)]
    pub message_types: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_message_type: Option<String>,
    #[serde(default)]
    pub bindings: Vec<TopicTypeBinding>,
    #[serde(default = "default_true")]
    pub use_embedded_timestamp: bool,
    #[serde(default = "default_timestamp_field")]
    pub timestamp_field: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
}

impl Default for SchemaConfigSnapshot {
    fn default() -> Self {
        Self {
            files: Vec::new(),
            sources: Vec::new(),
            message_types: Vec::new(),
            default_message_type: None,
            bindings: Vec::new(),
            use_embedded_timestamp: true,
            timestamp_field: default_timestamp_field(),
            last_error: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeStateSnapshot {
    pub host_prefix: String,
    pub zenoh: ZenohStreamConfig,
    #[serde(default)]
    pub streams: Vec<StreamStatus>,
    #[serde(default)]
    pub protobuf: SchemaConfigSnapshot,
    #[serde(default)]
    pub flatbuffers: SchemaConfigSnapshot,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
}

impl RuntimeStateSnapshot {
    pub fn schema(&self, kind: SchemaKind) -> &SchemaConfigSnapshot {
        match kind {
            SchemaKind::Protobuf => &self.protobuf,
            SchemaKind::FlatBuffers => &self.flatbuffers,
        }
    }
}

impl Default for RuntimeStateSnapshot {
    fn default() -> Self {
        Self {
            host_prefix: DEFAULT_HOST_PREFIX.to_string(),
            zenoh: ZenohStreamConfig::default(),
            streams: Vec::new(),
            protobuf: SchemaConfigSnapshot::default(),
            flatbuffers: SchemaConfigSnapshot::default(),
            last_error: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum RuntimeCommand {
    SetHostPrefix {
        host_prefix: String,
    },
    ConfigureZenoh(ZenohStreamConfig),
    AddSocketStream(SocketStreamConfig),
    SetStreamEnabled {
        id: String,
        enabled: bool,
    },
    RemoveStream {
        id: String,
    },
    UpsertSchemaFiles {
        kind: SchemaKind,
        files: Vec<SchemaSourceFile>,
        #[serde(default)]
        replace: bool,
    },
    RemoveSchemaFile {
        kind: SchemaKind,
        name: String,
    },
    ConfigureSchemaBindings {
        kind: SchemaKind,
        #[serde(default)]
        default_message_type: Option<String>,
        #[serde(default)]
        bindings: Vec<TopicTypeBinding>,
        #[serde(default = "default_true")]
        use_embedded_timestamp: bool,
        #[serde(default = "default_timestamp_field")]
        timestamp_field: String,
    },
}
