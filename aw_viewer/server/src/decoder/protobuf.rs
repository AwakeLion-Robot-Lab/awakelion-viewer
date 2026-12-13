use std::collections::{BTreeMap, BTreeSet};

use awakelion_protocol::{PayloadFormat, SchemaKind};
use prost_reflect::{DescriptorPool, DynamicMessage, MessageDescriptor, SerializeOptions};
use protox::Compiler;
use protox::file::{ChainFileResolver, File, FileResolver, GoogleFileResolver};
use serde::Serialize;
use serde_json::Value;

use super::{SchemaPool, normalize_schema_name};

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
        let normalized = normalize_schema_name(name);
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

#[derive(Debug, Default)]
pub(super) struct ProtobufPool {
    pool: DescriptorPool,
}

impl SchemaPool for ProtobufPool {
    type TypeHandle = MessageDescriptor;
    const KIND: SchemaKind = SchemaKind::Protobuf;
    const FORMAT: PayloadFormat = PayloadFormat::Protobuf;

    fn compile(sources: &BTreeMap<String, String>) -> Result<(Self, Vec<String>), String> {
        if sources.is_empty() {
            return Ok((Self::default(), Vec::new()));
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
        Ok((Self { pool }, message_types))
    }

    fn resolve(&self, type_name: &str) -> Option<Self::TypeHandle> {
        self.pool.get_message_by_name(type_name)
    }

    fn type_name(handle: &Self::TypeHandle) -> String {
        handle.full_name().to_string()
    }

    fn decode_value(handle: &Self::TypeHandle, bytes: &[u8]) -> Result<Value, String> {
        let message = DynamicMessage::decode(handle.clone(), bytes)
            .map_err(|err| format!("protobuf decode failed: {err}"))?;
        let options = SerializeOptions::new()
            .skip_default_fields(false)
            .use_proto_field_name(true)
            .stringify_64_bit_integers(false);
        serde_json::to_value(DynamicMessageJson {
            message: &message,
            options,
        })
        .map_err(|err| format!("protobuf json mapping failed: {err}"))
    }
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
