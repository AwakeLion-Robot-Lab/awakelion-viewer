use std::fmt;
use std::str::FromStr;

use chrono::DateTime;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

use crate::wire::ProtocolError;

pub const LOG_LEVELS: [&str; 6] = ["DEBUG", "INFO", "NOTICE", "WARN", "ERROR", "FATAL"];

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct LogLevel(String);

impl LogLevel {
    pub fn parse(raw: &str) -> Result<Self, ProtocolError> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(ProtocolError::InvalidField {
                field: "level",
                reason: "level must not be empty".to_string(),
            });
        }
        let upper = trimmed.to_ascii_uppercase();
        if !is_valid_level(&upper) {
            return Err(ProtocolError::InvalidField {
                field: "level",
                reason: format!("invalid log level '{raw}'"),
            });
        }
        Ok(Self(upper))
    }

    pub fn parse_optional(raw: &str) -> Result<Option<Self>, ProtocolError> {
        if raw.trim().is_empty() {
            return Ok(None);
        }
        Self::parse(raw).map(Some)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn severity_rank(&self) -> Option<u8> {
        level_severity_rank(&self.0)
    }
}

pub fn level_severity_rank(level: &str) -> Option<u8> {
    match level.trim().to_ascii_uppercase().as_str() {
        "TRACE" | "VERBOSE" => Some(0),
        "DEBUG" | "DBG" => Some(1),
        "INFO" | "INF" => Some(2),
        "NOTICE" | "NTC" => Some(3),
        "WARN" | "WARNING" | "WRN" => Some(4),
        "ERROR" | "ERR" => Some(5),
        "FATAL" | "CRITICAL" | "CRIT" | "EMERG" | "EMERGENCY" | "ALERT" | "PANIC" => Some(6),
        _ => None,
    }
}

impl fmt::Display for LogLevel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl AsRef<str> for LogLevel {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl PartialEq<str> for LogLevel {
    fn eq(&self, other: &str) -> bool {
        self.0 == other
    }
}

impl PartialEq<&str> for LogLevel {
    fn eq(&self, other: &&str) -> bool {
        self.0 == *other
    }
}

impl FromStr for LogLevel {
    type Err = ProtocolError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}

impl TryFrom<&str> for LogLevel {
    type Error = ProtocolError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        Self::parse(value)
    }
}

impl Serialize for LogLevel {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for LogLevel {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Self::parse(&raw).map_err(serde::de::Error::custom)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum LogTimestamp {
    Text(String),
    Integer(i64),
    Float(f64),
}

impl LogTimestamp {
    pub fn to_unix_millis(&self) -> Option<i64> {
        match self {
            Self::Text(_) => None,
            Self::Integer(raw) => {
                let abs = raw.unsigned_abs();
                if abs >= 1_000_000_000_000_000_000 {
                    Some(raw / 1_000_000)
                } else if abs >= 1_000_000_000_000_000 {
                    Some(raw / 1_000)
                } else if abs >= 1_000_000_000_000 {
                    Some(*raw)
                } else if abs >= 1_000_000_000 {
                    raw.checked_mul(1_000)
                } else {
                    Some(*raw)
                }
            }
            Self::Float(raw) => {
                if !raw.is_finite() {
                    return None;
                }
                let abs = raw.abs();
                let ms = if abs >= 1e18 {
                    raw / 1e6
                } else if abs >= 1e15 {
                    raw / 1e3
                } else if abs >= 1e12 {
                    *raw
                } else if abs >= 1e9 {
                    raw * 1e3
                } else {
                    *raw
                };
                if ms.is_finite() {
                    Some(ms.trunc() as i64)
                } else {
                    None
                }
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LogRecord {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hostname: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<LogTimestamp>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<LogLevel>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tid: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub function_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<String>,
    pub msg: String,
}

impl LogRecord {
    pub fn level_str(&self) -> Option<&str> {
        self.level.as_ref().map(LogLevel::as_str)
    }

    pub fn format_location(&self) -> Option<String> {
        let file = self.file_name.as_ref()?;
        let mut out = file.clone();
        if let Some(func) = &self.function_name {
            out.push(':');
            out.push_str(func);
        }
        if let Some(line) = &self.line {
            out.push(':');
            out.push_str(line);
        }
        Some(out)
    }
}

pub fn is_valid_level(level: &str) -> bool {
    let bytes = level.as_bytes();
    if bytes.is_empty() || bytes.len() > 16 {
        return false;
    }
    if !bytes[0].is_ascii_uppercase() {
        return false;
    }
    bytes[1..]
        .iter()
        .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || *b == b'_' || *b == b'-')
}

pub(crate) fn optional_string(
    value: Option<&Value>,
    field: &'static str,
    allow_number: bool,
    trim: bool,
) -> Result<Option<String>, ProtocolError> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => {
            let candidate = if trim { s.trim() } else { s.as_str() };
            if candidate.is_empty() {
                Ok(None)
            } else {
                Ok(Some(candidate.to_string()))
            }
        }
        Some(Value::Number(n)) if allow_number => Ok(Some(n.to_string())),
        Some(_) => Err(ProtocolError::InvalidField {
            field,
            reason: "unexpected JSON value type".to_string(),
        }),
    }
}

pub fn parse_timestamp(value: Option<&Value>) -> Result<Option<LogTimestamp>, ProtocolError> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(LogTimestamp::Text(s.clone()))),
        Some(Value::Number(n)) => {
            if let Some(i) = n.as_i64() {
                Ok(Some(LogTimestamp::Integer(i)))
            } else if let Some(u) = n.as_u64() {
                if let Ok(i) = i64::try_from(u) {
                    Ok(Some(LogTimestamp::Integer(i)))
                } else {
                    Ok(Some(LogTimestamp::Float(u as f64)))
                }
            } else if let Some(f) = n.as_f64().filter(|v| v.is_finite()) {
                Ok(Some(LogTimestamp::Float(f)))
            } else {
                Err(ProtocolError::InvalidField {
                    field: "timestamp",
                    reason: "non-finite numeric timestamp".to_string(),
                })
            }
        }
        Some(_) => Err(ProtocolError::InvalidField {
            field: "timestamp",
            reason: "timestamp must be string or number".to_string(),
        }),
    }
}

pub(crate) fn first_present<'a>(
    map: &'a serde_json::Map<String, Value>,
    keys: &[&str],
) -> Option<&'a Value> {
    keys.iter().find_map(|key| map.get(*key))
}

pub fn normalize_log_record(value: &Value) -> Result<LogRecord, ProtocolError> {
    let map = value
        .as_object()
        .ok_or(ProtocolError::ExpectedObject("log record"))?;

    let msg = first_present(map, &["msg", "message"])
        .and_then(Value::as_str)
        .ok_or(ProtocolError::InvalidField {
            field: "msg",
            reason: "msg must be a string".to_string(),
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
    let raw_level = optional_string(
        first_present(map, &["level", "lvl", "severity"]),
        "level",
        false,
        false,
    )?;
    let level = match raw_level {
        Some(text) => LogLevel::parse_optional(&text)?,
        None => None,
    };
    let tid = optional_string(
        first_present(map, &["tid", "thread_id", "thread"]),
        "tid",
        true,
        false,
    )?;
    let file_name = optional_string(
        first_present(map, &["file_name", "file"]),
        "file_name",
        false,
        false,
    )?;
    let function_name = optional_string(
        first_present(map, &["function_name", "function", "func"]),
        "function_name",
        false,
        false,
    )?;
    let line = optional_string(map.get("line"), "line", true, false)?;
    let timestamp = parse_timestamp(first_present(map, &["timestamp", "ts", "time"]))?;

    Ok(LogRecord {
        client_id,
        hostname,
        timestamp,
        level,
        tid,
        file_name,
        function_name,
        line,
        msg,
    })
}

pub fn format_timestamp_utc(timestamp: &LogTimestamp) -> String {
    match timestamp {
        LogTimestamp::Text(text) => text.clone(),
        _ => {
            let Some(ms) = timestamp.to_unix_millis() else {
                return String::new();
            };
            match DateTime::from_timestamp_millis(ms) {
                Some(dt) => dt.format("%Y-%m-%d %H:%M:%S%.3f").to_string(),
                None => String::new(),
            }
        }
    }
}
