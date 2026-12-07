use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::sync::{Mutex, RwLock};

use awakelion_protocol::{
    LogTimestamp, PayloadEncoding, PayloadFormat, ProtoSourceFile, ProtobufConfigSnapshot,
    TopicTypeBinding, parse_timestamp,
};
use prost_reflect::{DescriptorPool, DynamicMessage, MessageDescriptor, SerializeOptions};
use protox::Compiler;
use protox::file::{ChainFileResolver, File, FileResolver, GoogleFileResolver};
use serde::Serialize;
use serde_json::{Value, json};

const MAX_DECODE_BYTES: usize = 256 * 1024;
const MAX_HEX_PREVIEW_BYTES: usize = 64;

#[derive(Debug, Clone, PartialEq)]
pub struct DecodedPayload {
    pub value: Value,
    pub format: PayloadFormat,
    pub schema: Option<String>,
    pub embedded_timestamp: Option<LogTimestamp>,
}

impl DecodedPayload {
    fn plain(value: Value, format: PayloadFormat) -> Self {
        Self {
            value,
            format,
            schema: None,
            embedded_timestamp: None,
        }
    }
}

struct DynamicMessageJson<'a> {
    message: &'a DynamicMessage,
    options: SerializeOptions,
}

impl Serialize for DynamicMessageJson<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.message
            .serialize_with_options(serializer, &self.options)
    }
}

struct InMemoryFileResolver {
    files: BTreeMap<String, String>,
}

impl FileResolver for InMemoryFileResolver {
    fn open_file(&self, name: &str) -> Result<File, protox::Error> {
        let normalized = normalize_proto_name(name);
        if let Some(source) = self.files.get(&normalized) {
            return File::from_source(&normalized, source);
        }
        if let Some((matched_name, source)) = self
            .files
            .iter()
            .find(|(key, _)| key.rsplit('/').next() == Some(normalized.as_str()))
        {
            return File::from_source(matched_name, source);
        }
        Err(protox::Error::file_not_found(name))
    }
}

#[derive(Debug)]
struct DecoderState {
    proto_sources: BTreeMap<String, String>,
    pool: DescriptorPool,
    message_types: Vec<String>,
    default_message_type: Option<String>,
    bindings: Vec<TopicTypeBinding>,
    use_embedded_timestamp: bool,
    timestamp_field: String,
    last_error: Option<String>,
}

impl Default for DecoderState {
    fn default() -> Self {
        Self {
            proto_sources: BTreeMap::new(),
            pool: DescriptorPool::new(),
            message_types: Vec::new(),
            default_message_type: None,
            bindings: Vec::new(),
            use_embedded_timestamp: true,
            timestamp_field: "timestamp".to_string(),
            last_error: None,
        }
    }
}

#[derive(Debug, Default)]
pub struct DecoderRegistry {
    compile_lock: Mutex<()>,
    state: RwLock<DecoderState>,
}

impl DecoderRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn snapshot(&self) -> ProtobufConfigSnapshot {
        let state = self.state.read().expect("decoder registry read lock");
        snapshot_from_state(&state)
    }

    pub fn has_default_message_type(&self) -> bool {
        let state = self.state.read().expect("decoder registry read lock");
        state.default_message_type.is_some()
    }

    pub fn upsert_proto_files(
        &self,
        files: Vec<ProtoSourceFile>,
        replace: bool,
    ) -> Result<ProtobufConfigSnapshot, String> {
        self.mutate_proto_sources(true, |sources| {
            if replace {
                sources.clear();
            }
            for file in files {
                let name = normalize_proto_name(&file.name);
                if name.is_empty() {
                    return Err("proto file name must not be empty".to_string());
                }
                if file.content.trim().is_empty() {
                    return Err(format!("proto file '{name}' content must not be empty"));
                }
                sources.insert(name, file.content);
            }
            Ok(())
        })
    }

    pub fn remove_proto_file(&self, name: &str) -> Result<ProtobufConfigSnapshot, String> {
        let normalized = normalize_proto_name(name);
        self.mutate_proto_sources(false, |sources| {
            if sources.remove(&normalized).is_none() {
                return Err(format!("proto file '{normalized}' is not loaded"));
            }
            Ok(())
        })
    }

    fn mutate_proto_sources(
        &self,
        auto_select_single_default: bool,
        mutate: impl FnOnce(&mut BTreeMap<String, String>) -> Result<(), String>,
    ) -> Result<ProtobufConfigSnapshot, String> {
        let _compile_guard = self
            .compile_lock
            .lock()
            .expect("decoder registry compile lock");
        let mut next_sources = self
            .state
            .read()
            .expect("decoder registry read lock")
            .proto_sources
            .clone();

        if let Err(err) = mutate(&mut next_sources) {
            self.state
                .write()
                .expect("decoder registry write lock")
                .last_error = Some(err.clone());
            return Err(err);
        }

        let compiled = compile_proto_sources(&next_sources);
        let mut state = self.state.write().expect("decoder registry write lock");
        match compiled {
            Ok((pool, message_types)) => {
                state.proto_sources = next_sources;
                state.pool = pool;
                state.message_types = message_types;
                state.last_error = None;
                prune_invalid_selections(&mut state);
                if auto_select_single_default
                    && state.default_message_type.is_none()
                    && state.message_types.len() == 1
                {
                    state.default_message_type = state.message_types.first().cloned();
                }
                Ok(snapshot_from_state(&state))
            }
            Err(err) => {
                state.last_error = Some(err.clone());
                Err(err)
            }
        }
    }

    pub fn configure_bindings(
        &self,
        default_message_type: Option<String>,
        bindings: Vec<TopicTypeBinding>,
        use_embedded_timestamp: bool,
        timestamp_field: String,
    ) -> Result<ProtobufConfigSnapshot, String> {
        let mut state = self.state.write().expect("decoder registry write lock");

        let normalized_default = default_message_type
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        if let Some(ref msg_type) = normalized_default
            && state.pool.get_message_by_name(msg_type).is_none()
        {
            let err = format!("unknown protobuf default message type '{msg_type}'");
            state.last_error = Some(err.clone());
            return Err(err);
        }

        let mut cleaned_bindings = Vec::with_capacity(bindings.len());
        for binding in bindings {
            let pattern = binding.topic_pattern.trim().to_string();
            let message_type = binding.message_type.trim().to_string();
            if pattern.is_empty() {
                let err = "topic pattern must not be empty".to_string();
                state.last_error = Some(err.clone());
                return Err(err);
            }
            if state.pool.get_message_by_name(&message_type).is_none() {
                let err = format!(
                    "unknown protobuf message type '{message_type}' for pattern '{pattern}'"
                );
                state.last_error = Some(err.clone());
                return Err(err);
            }
            cleaned_bindings.push(TopicTypeBinding {
                topic_pattern: pattern,
                message_type,
            });
        }

        let cleaned_ts_field = timestamp_field.trim();
        state.default_message_type = normalized_default;
        state.bindings = cleaned_bindings;
        state.use_embedded_timestamp = use_embedded_timestamp;
        state.timestamp_field = if cleaned_ts_field.is_empty() {
            "timestamp".to_string()
        } else {
            cleaned_ts_field.to_string()
        };
        state.last_error = None;

        Ok(snapshot_from_state(&state))
    }

    pub fn decode_payload(
        &self,
        topic: &str,
        bytes: &[u8],
        encoding_hint: &str,
        preferred: PayloadEncoding,
    ) -> DecodedPayload {
        if bytes.len() > MAX_DECODE_BYTES {
            return DecodedPayload::plain(
                json!({
                    "encoding": effective_encoding_label(encoding_hint, preferred),
                    "bytes": bytes.len(),
                    "truncated": true,
                    "hex_preview": format_hex_preview(bytes, MAX_HEX_PREVIEW_BYTES),
                }),
                PayloadFormat::Binary,
            );
        }

        let enc_lower = encoding_hint.to_ascii_lowercase();
        let schema_hint = extract_encoding_schema(encoding_hint);
        let explicit_proto = preferred == PayloadEncoding::Protobuf
            || enc_lower.contains("protobuf")
            || enc_lower.contains("proto");

        let (descriptor_opt, has_explicit_binding, use_embedded_ts, ts_field) = {
            let state = self.state.read().expect("decoder registry read lock");
            let bound_name = state
                .bindings
                .iter()
                .find(|binding| topic_matches_pattern(&binding.topic_pattern, topic))
                .map(|binding| binding.message_type.as_str());

            let resolved_name = schema_hint
                .as_deref()
                .filter(|name| state.pool.get_message_by_name(name).is_some())
                .or(bound_name)
                .or_else(|| {
                    if explicit_proto {
                        state.default_message_type.as_deref()
                    } else {
                        None
                    }
                });

            let descriptor = resolved_name.and_then(|name| state.pool.get_message_by_name(name));
            (
                descriptor,
                bound_name.is_some(),
                state.use_embedded_timestamp,
                state.timestamp_field.clone(),
            )
        };

        if explicit_proto || has_explicit_binding {
            if let Some(desc) = descriptor_opt {
                match decode_protobuf_dynamic(&desc, bytes, use_embedded_ts, &ts_field) {
                    Ok(decoded) => return decoded,
                    Err(err) => {
                        if explicit_proto {
                            return DecodedPayload {
                                value: json!({
                                    "encoding": effective_encoding_label(encoding_hint, preferred),
                                    "schema": desc.full_name(),
                                    "bytes": bytes.len(),
                                    "hex_preview": format_hex_preview(bytes, MAX_HEX_PREVIEW_BYTES),
                                    "protobuf_error": err,
                                }),
                                format: PayloadFormat::Protobuf,
                                schema: Some(desc.full_name().to_string()),
                                embedded_timestamp: None,
                            };
                        }
                    }
                }
            } else if explicit_proto {
                let notice = match schema_hint {
                    Some(schema) => {
                        format!("protobuf schema '{schema}' is not loaded in Viewer")
                    }
                    None => format!(
                        "no .proto schema bound for topic '{topic}'; load a .proto file in Protocols -> Protobuf"
                    ),
                };
                return DecodedPayload {
                    value: json!({
                        "encoding": effective_encoding_label(encoding_hint, preferred),
                        "bytes": bytes.len(),
                        "hex_preview": format_hex_preview(bytes, MAX_HEX_PREVIEW_BYTES),
                        "protobuf_notice": notice,
                    }),
                    format: PayloadFormat::Protobuf,
                    schema: None,
                    embedded_timestamp: None,
                };
            }
        }

        decode_non_protobuf(bytes, encoding_hint, &enc_lower, preferred)
    }
}

fn decode_protobuf_dynamic(
    desc: &MessageDescriptor,
    bytes: &[u8],
    use_embedded_timestamp: bool,
    timestamp_field: &str,
) -> Result<DecodedPayload, String> {
    let message = DynamicMessage::decode(desc.clone(), bytes)
        .map_err(|err| format!("protobuf decode failed: {err}"))?;
    let options = SerializeOptions::new()
        .skip_default_fields(false)
        .use_proto_field_name(true)
        .stringify_64_bit_integers(false);
    let value = serde_json::to_value(DynamicMessageJson {
        message: &message,
        options,
    })
    .map_err(|err| format!("protobuf json mapping failed: {err}"))?;

    let embedded_timestamp = if use_embedded_timestamp {
        extract_embedded_timestamp(&value, timestamp_field)
    } else {
        None
    };

    Ok(DecodedPayload {
        value,
        format: PayloadFormat::Protobuf,
        schema: Some(desc.full_name().to_string()),
        embedded_timestamp,
    })
}

fn decode_non_protobuf(
    bytes: &[u8],
    encoding_hint: &str,
    enc_lower: &str,
    preferred: PayloadEncoding,
) -> DecodedPayload {
    match preferred {
        PayloadEncoding::Json => {
            if let Ok(value) = serde_json::from_slice::<Value>(bytes) {
                return DecodedPayload::plain(value, PayloadFormat::Json);
            }
        }
        PayloadEncoding::MsgPack => {
            if let Ok(value) = rmp_serde::from_slice::<Value>(bytes) {
                return DecodedPayload::plain(value, PayloadFormat::MsgPack);
            }
        }
        PayloadEncoding::Text => {
            if let Ok(text) = std::str::from_utf8(bytes) {
                return DecodedPayload::plain(Value::String(text.to_string()), PayloadFormat::Text);
            }
        }
        PayloadEncoding::Auto | PayloadEncoding::Protobuf => {
            if enc_lower.contains("json")
                && let Ok(value) = serde_json::from_slice::<Value>(bytes)
            {
                return DecodedPayload::plain(value, PayloadFormat::Json);
            }

            if (enc_lower.contains("msgpack") || enc_lower.contains("messagepack"))
                && let Ok(value) = rmp_serde::from_slice::<Value>(bytes)
            {
                return DecodedPayload::plain(value, PayloadFormat::MsgPack);
            }

            if let Ok(value) = serde_json::from_slice::<Value>(bytes) {
                return DecodedPayload::plain(value, PayloadFormat::Json);
            }

            if looks_like_msgpack_container(bytes)
                && let Ok(value) = rmp_serde::from_slice::<Value>(bytes)
                && matches!(value, Value::Object(_) | Value::Array(_))
            {
                return DecodedPayload::plain(value, PayloadFormat::MsgPack);
            }

            if let Ok(text) = std::str::from_utf8(bytes) {
                return DecodedPayload::plain(Value::String(text.to_string()), PayloadFormat::Text);
            }
        }
    }

    DecodedPayload::plain(
        json!({
            "encoding": effective_encoding_label(encoding_hint, preferred),
            "bytes": bytes.len(),
            "hex_preview": format_hex_preview(bytes, MAX_HEX_PREVIEW_BYTES),
        }),
        PayloadFormat::Binary,
    )
}

fn compile_proto_sources(
    sources: &BTreeMap<String, String>,
) -> Result<(DescriptorPool, Vec<String>), String> {
    if sources.is_empty() {
        return Ok((DescriptorPool::new(), Vec::new()));
    }

    let mut chain = ChainFileResolver::new();
    chain.add(InMemoryFileResolver {
        files: sources.clone(),
    });
    chain.add(GoogleFileResolver::new());

    let mut compiler = Compiler::with_file_resolver(chain);
    compiler.include_imports(true).include_source_info(false);

    let names: Vec<String> = sources.keys().cloned().collect();
    compiler
        .open_files(names.iter().map(String::as_str))
        .map_err(|err| format!("proto compile error: {err}"))?;

    let pool = compiler.descriptor_pool();
    let user_file_set: BTreeSet<&str> = sources.keys().map(String::as_str).collect();
    let mut message_types = Vec::new();
    for file in pool.files() {
        if user_file_set.contains(file.name()) {
            for message in file.messages() {
                collect_message_names(&message, &mut message_types);
            }
        }
    }
    message_types.sort();
    message_types.dedup();
    Ok((pool, message_types))
}

fn collect_message_names(desc: &MessageDescriptor, out: &mut Vec<String>) {
    if desc.is_map_entry() {
        return;
    }
    out.push(desc.full_name().to_string());
    for nested in desc.child_messages() {
        collect_message_names(&nested, out);
    }
}

fn prune_invalid_selections(state: &mut DecoderState) {
    if let Some(ref default_type) = state.default_message_type
        && state.pool.get_message_by_name(default_type).is_none()
    {
        state.default_message_type = None;
    }
    state.bindings.retain(|binding| {
        state
            .pool
            .get_message_by_name(&binding.message_type)
            .is_some()
    });
}

fn snapshot_from_state(state: &DecoderState) -> ProtobufConfigSnapshot {
    ProtobufConfigSnapshot {
        files: state.proto_sources.keys().cloned().collect(),
        sources: state
            .proto_sources
            .iter()
            .map(|(name, content)| ProtoSourceFile {
                name: name.clone(),
                content: content.clone(),
            })
            .collect(),
        message_types: state.message_types.clone(),
        default_message_type: state.default_message_type.clone(),
        bindings: state.bindings.clone(),
        use_embedded_timestamp: state.use_embedded_timestamp,
        timestamp_field: state.timestamp_field.clone(),
        last_error: state.last_error.clone(),
    }
}

fn normalize_proto_name(raw: &str) -> String {
    raw.trim()
        .replace('\\', "/")
        .trim_start_matches("./")
        .trim_matches('/')
        .to_string()
}

fn extract_encoding_schema(encoding_hint: &str) -> Option<String> {
    let (_, schema) = encoding_hint.split_once(';')?;
    let trimmed = schema.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn effective_encoding_label(encoding_hint: &str, preferred: PayloadEncoding) -> &str {
    let trimmed = encoding_hint.trim();
    if !trimmed.is_empty() {
        trimmed
    } else {
        preferred.as_str()
    }
}

fn extract_embedded_timestamp(value: &Value, field: &str) -> Option<LogTimestamp> {
    let map = value.as_object()?;
    let candidate = map
        .get(field)
        .or_else(|| if field != "ts" { map.get("ts") } else { None })?;
    if let Value::Object(ts_obj) = candidate {
        let secs = ts_obj.get("seconds")?.as_i64()?;
        let nanos = ts_obj.get("nanos").and_then(Value::as_i64).unwrap_or(0);
        if secs == 0 && nanos == 0 {
            return None;
        }
        let ms = secs.saturating_mul(1000).saturating_add(nanos / 1_000_000);
        return Some(LogTimestamp::Integer(ms));
    }
    match parse_timestamp(Some(candidate)).ok().flatten()? {
        LogTimestamp::Integer(0) | LogTimestamp::Float(0.0) => None,
        ts => Some(ts),
    }
}

fn looks_like_msgpack_container(bytes: &[u8]) -> bool {
    matches!(
        bytes.first().copied(),
        Some(0x80..=0x8f | 0x90..=0x9f | 0xdc..=0xdf)
    )
}

fn format_hex_preview(bytes: &[u8], max_bytes: usize) -> String {
    let shown = bytes.len().min(max_bytes);
    let mut out = String::with_capacity(shown * 3 + 4);
    for (idx, byte) in bytes[..shown].iter().enumerate() {
        if idx > 0 {
            out.push(' ');
        }
        let _ = write!(out, "{byte:02x}");
    }
    if bytes.len() > shown {
        out.push_str(" ...");
    }
    out
}

fn topic_matches_pattern(pattern: &str, topic: &str) -> bool {
    let p_segs: Vec<&str> = pattern
        .trim()
        .trim_matches('/')
        .split('/')
        .filter(|s| !s.is_empty())
        .collect();
    let t_segs: Vec<&str> = topic
        .trim()
        .trim_matches('/')
        .split('/')
        .filter(|s| !s.is_empty())
        .collect();
    match_segments(&p_segs, &t_segs)
}

fn wildcard_match<P, T>(
    pattern: &[P],
    target: &[T],
    is_wild: impl Fn(&P) -> bool,
    eq: impl Fn(&P, &T) -> bool,
) -> bool {
    let (m, n) = (pattern.len(), target.len());
    let mut dp = vec![vec![false; n + 1]; m + 1];
    dp[0][0] = true;
    for i in 1..=m {
        if is_wild(&pattern[i - 1]) {
            dp[i][0] = dp[i - 1][0];
        }
    }
    for i in 1..=m {
        for j in 1..=n {
            dp[i][j] = if is_wild(&pattern[i - 1]) {
                dp[i - 1][j] || dp[i][j - 1]
            } else {
                dp[i - 1][j - 1] && eq(&pattern[i - 1], &target[j - 1])
            };
        }
    }
    dp[m][n]
}

fn match_segments(pattern: &[&str], target: &[&str]) -> bool {
    wildcard_match(
        pattern,
        target,
        |seg| *seg == "**",
        |p, t| match_single_segment(p, t),
    )
}

fn match_single_segment(pattern: &str, target: &str) -> bool {
    if pattern == "*" {
        return true;
    }
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = target.chars().collect();
    wildcard_match(&p, &t, |ch| *ch == '*', |a, b| a == b)
}
