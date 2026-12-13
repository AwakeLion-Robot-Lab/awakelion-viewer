mod flatbuffers;
mod protobuf;

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::sync::{Mutex, RwLock};

use awakelion_protocol::{
    LogTimestamp, PayloadEncoding, PayloadFormat, SchemaConfigSnapshot, SchemaKind,
    SchemaSourceFile, TopicTypeBinding, parse_timestamp,
};
use serde_json::{Value, json};

use self::flatbuffers::FlatBuffersPool;
use self::protobuf::ProtobufPool;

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

pub(super) trait SchemaPool: Default {
    type TypeHandle: Clone;
    const KIND: SchemaKind;
    const FORMAT: PayloadFormat;

    fn compile(sources: &BTreeMap<String, String>) -> Result<(Self, Vec<String>), String>;
    fn resolve(&self, type_name: &str) -> Option<Self::TypeHandle>;
    fn type_name(handle: &Self::TypeHandle) -> String;
    fn decode_value(handle: &Self::TypeHandle, bytes: &[u8]) -> Result<Value, String>;
}

#[derive(Debug)]
struct SchemaState<P> {
    sources: BTreeMap<String, String>,
    pool: P,
    message_types: Vec<String>,
    default_message_type: Option<String>,
    bindings: Vec<TopicTypeBinding>,
    use_embedded_timestamp: bool,
    timestamp_field: String,
    last_error: Option<String>,
}

impl<P: Default> Default for SchemaState<P> {
    fn default() -> Self {
        Self {
            sources: BTreeMap::new(),
            pool: P::default(),
            message_types: Vec::new(),
            default_message_type: None,
            bindings: Vec::new(),
            use_embedded_timestamp: true,
            timestamp_field: "timestamp".to_string(),
            last_error: None,
        }
    }
}

struct DecodeRequest<'a> {
    topic: &'a str,
    bytes: &'a [u8],
    encoding_hint: &'a str,
    preferred: PayloadEncoding,
    schema_hint: Option<&'a str>,
}

struct ResolvedDecoder<H> {
    handle: Option<H>,
    has_binding: bool,
    use_embedded_ts: bool,
    ts_field: String,
}

#[derive(Debug, Default)]
struct SchemaStore<P: SchemaPool> {
    compile_lock: Mutex<()>,
    state: RwLock<SchemaState<P>>,
}

impl<P: SchemaPool> SchemaStore<P> {
    fn snapshot(&self) -> SchemaConfigSnapshot {
        let state = self.state.read().expect("schema store read lock");
        snapshot_from_state(&state)
    }

    fn has_default_type(&self) -> bool {
        self.state
            .read()
            .expect("schema store read lock")
            .default_message_type
            .is_some()
    }

    fn upsert_files(
        &self,
        files: Vec<SchemaSourceFile>,
        replace: bool,
    ) -> Result<SchemaConfigSnapshot, String> {
        let ext = P::KIND.file_extension();
        self.mutate_sources(true, |sources| {
            if replace {
                sources.clear();
            }
            for file in files {
                let name = normalize_schema_name(&file.name);
                if name.is_empty() {
                    return Err(format!("{ext} file name must not be empty"));
                }
                if file.content.trim().is_empty() {
                    return Err(format!("{ext} file '{name}' content must not be empty"));
                }
                sources.insert(name, file.content);
            }
            Ok(())
        })
    }

    fn remove_file(&self, name: &str) -> Result<SchemaConfigSnapshot, String> {
        let ext = P::KIND.file_extension();
        let normalized = normalize_schema_name(name);
        self.mutate_sources(false, |sources| {
            if sources.remove(&normalized).is_none() {
                return Err(format!("{ext} file '{normalized}' is not loaded"));
            }
            Ok(())
        })
    }

    fn mutate_sources(
        &self,
        auto_select_single_default: bool,
        mutate: impl FnOnce(&mut BTreeMap<String, String>) -> Result<(), String>,
    ) -> Result<SchemaConfigSnapshot, String> {
        let _compile_guard = self.compile_lock.lock().expect("schema store compile lock");
        let mut next_sources = self
            .state
            .read()
            .expect("schema store read lock")
            .sources
            .clone();

        if let Err(err) = mutate(&mut next_sources) {
            self.state
                .write()
                .expect("schema store write lock")
                .last_error = Some(err.clone());
            return Err(err);
        }

        let compiled = P::compile(&next_sources);
        let mut state = self.state.write().expect("schema store write lock");
        match compiled {
            Ok((pool, message_types)) => {
                state.sources = next_sources;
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

    fn configure_bindings(
        &self,
        default_message_type: Option<String>,
        bindings: Vec<TopicTypeBinding>,
        use_embedded_timestamp: bool,
        timestamp_field: String,
    ) -> Result<SchemaConfigSnapshot, String> {
        let kind_label = P::KIND.as_str();
        let mut state = self.state.write().expect("schema store write lock");

        let validated = (|| -> Result<(Option<String>, Vec<TopicTypeBinding>), String> {
            let normalized_default = default_message_type
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            if let Some(ref msg_type) = normalized_default
                && state.pool.resolve(msg_type).is_none()
            {
                return Err(format!(
                    "unknown {kind_label} default message type '{msg_type}'"
                ));
            }

            let mut cleaned_bindings = Vec::with_capacity(bindings.len());
            for binding in bindings {
                let pattern = binding.topic_pattern.trim().to_string();
                let message_type = binding.message_type.trim().to_string();
                if pattern.is_empty() {
                    return Err("topic pattern must not be empty".to_string());
                }
                if state.pool.resolve(&message_type).is_none() {
                    return Err(format!(
                        "unknown {kind_label} message type '{message_type}' for pattern '{pattern}'"
                    ));
                }
                cleaned_bindings.push(TopicTypeBinding {
                    topic_pattern: pattern,
                    message_type,
                });
            }
            Ok((normalized_default, cleaned_bindings))
        })();

        let (normalized_default, cleaned_bindings) = match validated {
            Ok(valid) => valid,
            Err(err) => {
                state.last_error = Some(err.clone());
                return Err(err);
            }
        };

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

    fn resolve_for_request(
        &self,
        req: &DecodeRequest<'_>,
        use_default: bool,
    ) -> ResolvedDecoder<P::TypeHandle> {
        let state = self.state.read().expect("schema store read lock");
        let bound_name = state
            .bindings
            .iter()
            .find(|binding| topic_matches_pattern(&binding.topic_pattern, req.topic))
            .map(|binding| binding.message_type.as_str());

        let handle = req
            .schema_hint
            .and_then(|name| state.pool.resolve(name))
            .or_else(|| bound_name.and_then(|name| state.pool.resolve(name)))
            .or_else(|| {
                use_default
                    .then(|| state.default_message_type.as_deref())
                    .flatten()
                    .and_then(|name| state.pool.resolve(name))
            });

        ResolvedDecoder {
            handle,
            has_binding: bound_name.is_some(),
            use_embedded_ts: state.use_embedded_timestamp,
            ts_field: state.timestamp_field.clone(),
        }
    }

    fn decode_with_handle(
        handle: &P::TypeHandle,
        bytes: &[u8],
        use_embedded_ts: bool,
        ts_field: &str,
    ) -> Result<DecodedPayload, (String, String)> {
        let type_name = P::type_name(handle);
        match P::decode_value(handle, bytes) {
            Ok(value) => {
                let embedded_timestamp = if use_embedded_ts {
                    extract_embedded_timestamp(&value, ts_field)
                } else {
                    None
                };
                Ok(DecodedPayload {
                    value,
                    format: P::FORMAT,
                    schema: Some(type_name),
                    embedded_timestamp,
                })
            }
            Err(err) => Err((type_name, err)),
        }
    }

    fn decode_explicit(&self, req: &DecodeRequest<'_>) -> DecodedPayload {
        let resolved = self.resolve_for_request(req, true);
        let kind_label = P::KIND.as_str();
        let Some(handle) = resolved.handle else {
            let notice = match req.schema_hint {
                Some(schema) => format!("{kind_label} schema '{schema}' is not loaded in Viewer"),
                None => format!(
                    "no {} schema bound for topic '{}'; load a {} file in Protocols -> {}",
                    P::KIND.file_extension(),
                    req.topic,
                    P::KIND.file_extension(),
                    P::KIND.display_name(),
                ),
            };
            let notice_key = format!("{kind_label}_notice");
            return DecodedPayload {
                value: json!({
                    "encoding": effective_encoding_label(req.encoding_hint, req.preferred),
                    "bytes": req.bytes.len(),
                    "hex_preview": format_hex_preview(req.bytes, MAX_HEX_PREVIEW_BYTES),
                    notice_key: notice,
                }),
                format: P::FORMAT,
                schema: None,
                embedded_timestamp: None,
            };
        };

        match Self::decode_with_handle(
            &handle,
            req.bytes,
            resolved.use_embedded_ts,
            &resolved.ts_field,
        ) {
            Ok(decoded) => decoded,
            Err((type_name, err)) => {
                let err_key = format!("{kind_label}_error");
                DecodedPayload {
                    value: json!({
                        "encoding": effective_encoding_label(req.encoding_hint, req.preferred),
                        "schema": type_name,
                        "bytes": req.bytes.len(),
                        "hex_preview": format_hex_preview(req.bytes, MAX_HEX_PREVIEW_BYTES),
                        err_key: err,
                    }),
                    format: P::FORMAT,
                    schema: Some(type_name),
                    embedded_timestamp: None,
                }
            }
        }
    }

    fn try_decode_bound(&self, req: &DecodeRequest<'_>) -> Option<DecodedPayload> {
        let resolved = self.resolve_for_request(req, false);
        if !resolved.has_binding {
            return None;
        }
        let handle = resolved.handle?;
        Self::decode_with_handle(
            &handle,
            req.bytes,
            resolved.use_embedded_ts,
            &resolved.ts_field,
        )
        .ok()
    }
}

#[derive(Debug, Default)]
pub struct DecoderRegistry {
    protobuf: SchemaStore<ProtobufPool>,
    flatbuffers: SchemaStore<FlatBuffersPool>,
}

impl DecoderRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn snapshot(&self, kind: SchemaKind) -> SchemaConfigSnapshot {
        match kind {
            SchemaKind::Protobuf => self.protobuf.snapshot(),
            SchemaKind::FlatBuffers => self.flatbuffers.snapshot(),
        }
    }

    pub fn default_binary_encoding(&self) -> Option<PayloadEncoding> {
        if self.protobuf.has_default_type() {
            Some(PayloadEncoding::Protobuf)
        } else if self.flatbuffers.has_default_type() {
            Some(PayloadEncoding::FlatBuffers)
        } else {
            None
        }
    }

    pub fn upsert_schema_files(
        &self,
        kind: SchemaKind,
        files: Vec<SchemaSourceFile>,
        replace: bool,
    ) -> Result<SchemaConfigSnapshot, String> {
        match kind {
            SchemaKind::Protobuf => self.protobuf.upsert_files(files, replace),
            SchemaKind::FlatBuffers => self.flatbuffers.upsert_files(files, replace),
        }
    }

    pub fn remove_schema_file(
        &self,
        kind: SchemaKind,
        name: &str,
    ) -> Result<SchemaConfigSnapshot, String> {
        match kind {
            SchemaKind::Protobuf => self.protobuf.remove_file(name),
            SchemaKind::FlatBuffers => self.flatbuffers.remove_file(name),
        }
    }

    pub fn configure_bindings(
        &self,
        kind: SchemaKind,
        default_message_type: Option<String>,
        bindings: Vec<TopicTypeBinding>,
        use_embedded_timestamp: bool,
        timestamp_field: String,
    ) -> Result<SchemaConfigSnapshot, String> {
        match kind {
            SchemaKind::Protobuf => self.protobuf.configure_bindings(
                default_message_type,
                bindings,
                use_embedded_timestamp,
                timestamp_field,
            ),
            SchemaKind::FlatBuffers => self.flatbuffers.configure_bindings(
                default_message_type,
                bindings,
                use_embedded_timestamp,
                timestamp_field,
            ),
        }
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

        let (media_raw, schema_hint) = split_encoding_hint(encoding_hint);
        let media_lower = media_raw.to_ascii_lowercase();
        let explicit_schema = match preferred {
            PayloadEncoding::Protobuf => Some(SchemaKind::Protobuf),
            PayloadEncoding::FlatBuffers => Some(SchemaKind::FlatBuffers),
            PayloadEncoding::Auto => {
                if media_lower.contains("flatbuffer") || media_lower.contains("fbs") {
                    Some(SchemaKind::FlatBuffers)
                } else if media_lower.contains("proto") {
                    Some(SchemaKind::Protobuf)
                } else {
                    None
                }
            }
            PayloadEncoding::Json | PayloadEncoding::MsgPack | PayloadEncoding::Text => None,
        };

        let req = DecodeRequest {
            topic,
            bytes,
            encoding_hint,
            preferred,
            schema_hint,
        };

        match explicit_schema {
            Some(SchemaKind::FlatBuffers) => return self.flatbuffers.decode_explicit(&req),
            Some(SchemaKind::Protobuf) => return self.protobuf.decode_explicit(&req),
            None => {}
        }
        if let Some(decoded) = self.protobuf.try_decode_bound(&req) {
            return decoded;
        }
        if let Some(decoded) = self.flatbuffers.try_decode_bound(&req) {
            return decoded;
        }

        decode_non_schema(bytes, encoding_hint, &media_lower, preferred)
    }
}

fn decode_non_schema(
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
        PayloadEncoding::Auto | PayloadEncoding::Protobuf | PayloadEncoding::FlatBuffers => {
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

fn prune_invalid_selections<P: SchemaPool>(state: &mut SchemaState<P>) {
    if let Some(ref default_type) = state.default_message_type
        && state.pool.resolve(default_type).is_none()
    {
        state.default_message_type = None;
    }
    state
        .bindings
        .retain(|binding| state.pool.resolve(&binding.message_type).is_some());
}

fn snapshot_from_state<P>(state: &SchemaState<P>) -> SchemaConfigSnapshot {
    SchemaConfigSnapshot {
        files: state.sources.keys().cloned().collect(),
        sources: state
            .sources
            .iter()
            .map(|(name, content)| SchemaSourceFile {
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

pub(super) fn normalize_schema_name(raw: &str) -> String {
    raw.trim()
        .replace('\\', "/")
        .trim_start_matches("./")
        .trim_matches('/')
        .to_string()
}

fn split_encoding_hint(encoding_hint: &str) -> (&str, Option<&str>) {
    match encoding_hint.split_once(';') {
        Some((media, schema)) => {
            let trimmed = schema.trim();
            let schema_opt = (!trimmed.is_empty()).then_some(trimmed);
            (media.trim(), schema_opt)
        }
        None => (encoding_hint.trim(), None),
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
    let n = target.len();
    let mut prev = vec![false; n + 1];
    let mut curr = vec![false; n + 1];
    prev[0] = true;

    for pat in pattern {
        let wild = is_wild(pat);
        curr[0] = wild && prev[0];
        for (j, item) in target.iter().enumerate() {
            curr[j + 1] = if wild {
                prev[j + 1] || curr[j]
            } else {
                prev[j] && eq(pat, item)
            };
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[n]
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
