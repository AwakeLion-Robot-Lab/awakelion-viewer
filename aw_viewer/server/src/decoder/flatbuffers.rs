use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use awakelion_protocol::{PayloadFormat, SchemaKind};
use planus_types::ast::{FloatType, IntegerType};
use planus_types::intermediate::{
    AssignMode, DeclarationIndex, DeclarationKind, Declarations, Enum, FloatLiteral,
    IntegerLiteral, Literal, SimpleType, TypeKind,
};
use serde_json::{Map, Number, Value, json};

use super::SchemaPool;

const MAX_NESTING_DEPTH: usize = 32;
static TEMP_DIR_SEQ: AtomicU64 = AtomicU64::new(1);

struct ScopedTempDir(PathBuf);

impl ScopedTempDir {
    fn create() -> Result<Self, String> {
        let seq = TEMP_DIR_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("awakelion-fbs-{}-{seq}", std::process::id()));
        fs::create_dir_all(&dir)
            .map_err(|err| format!("failed to prepare flatbuffers temp dir: {err}"))?;
        Ok(Self(dir))
    }

    fn write_relative(&self, relative: &str, content: &str) -> Result<PathBuf, String> {
        let rel_path = Path::new(relative);
        if rel_path.is_absolute()
            || rel_path.components().any(|c| {
                matches!(
                    c,
                    Component::ParentDir | Component::RootDir | Component::Prefix(_)
                )
            })
        {
            return Err(format!("invalid .fbs file path '{relative}'"));
        }
        let target = self.0.join(rel_path);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .map_err(|err| format!("failed to create directory for '{relative}': {err}"))?;
        }
        fs::write(&target, content)
            .map_err(|err| format!("failed to stage '{relative}': {err}"))?;
        Ok(target)
    }
}

impl Drop for ScopedTempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[derive(Debug, Clone)]
pub(super) struct FlatBuffersTypeHandle {
    declarations: Arc<Declarations>,
    index: DeclarationIndex,
    full_name: String,
}

#[derive(Debug, Default)]
pub(super) struct FlatBuffersPool {
    declarations: Option<Arc<Declarations>>,
    tables: BTreeMap<String, DeclarationIndex>,
}

impl SchemaPool for FlatBuffersPool {
    type TypeHandle = FlatBuffersTypeHandle;
    const KIND: SchemaKind = SchemaKind::FlatBuffers;
    const FORMAT: PayloadFormat = PayloadFormat::FlatBuffers;

    fn compile(sources: &BTreeMap<String, String>) -> Result<(Self, Vec<String>), String> {
        if sources.is_empty() {
            return Ok((Self::default(), Vec::new()));
        }

        let staging = ScopedTempDir::create()?;
        let mut paths = Vec::with_capacity(sources.len());
        for (name, content) in sources {
            paths.push(staging.write_relative(name, content)?);
        }

        let declarations = planus_translation::translate_files(&paths).ok_or_else(|| {
            "flatbuffers compile error: check .fbs syntax and includes".to_string()
        })?;
        let declarations = Arc::new(declarations);

        let mut tables = BTreeMap::new();
        for (idx, path, decl) in declarations.iter_declarations() {
            if matches!(decl.kind, DeclarationKind::Table(_)) {
                tables.insert(path.to_string(), idx);
            }
        }
        let message_types: Vec<String> = tables.keys().cloned().collect();
        Ok((
            Self {
                declarations: Some(declarations),
                tables,
            },
            message_types,
        ))
    }

    fn resolve(&self, type_name: &str) -> Option<Self::TypeHandle> {
        let declarations = self.declarations.as_ref()?;
        let &index = self.tables.get(type_name)?;
        Some(FlatBuffersTypeHandle {
            declarations: Arc::clone(declarations),
            index,
            full_name: type_name.to_string(),
        })
    }

    fn type_name(handle: &Self::TypeHandle) -> String {
        handle.full_name.clone()
    }

    fn decode_value(handle: &Self::TypeHandle, bytes: &[u8]) -> Result<Value, String> {
        let (buf, root_loc) = resolve_root_buffer(bytes)?;
        DecoderCtx {
            decls: &handle.declarations,
            buf,
        }
        .decode_table(root_loc, handle.index, 0)
    }
}

fn resolve_root_buffer(bytes: &[u8]) -> Result<(&[u8], usize), String> {
    if bytes.len() < 4 {
        return Err("flatbuffers payload is shorter than 4-byte root offset".to_string());
    }

    let first = read_u32(bytes, 0)? as usize;
    if let Some(resolved) = try_size_prefixed_root(bytes, first)? {
        return Ok(resolved);
    }
    if first >= 4 && TableView::parse(bytes, first).is_ok() {
        return Ok((bytes, first));
    }

    Err("flatbuffers root table offset or vtable is out of bounds".to_string())
}

fn try_size_prefixed_root(
    bytes: &[u8],
    prefix_len: usize,
) -> Result<Option<(&[u8], usize)>, String> {
    if bytes.len() < 8 || prefix_len.checked_add(4) != Some(bytes.len()) {
        return Ok(None);
    }
    let body = &bytes[4..];
    let root_loc = read_u32(body, 0)? as usize;
    if root_loc >= 4 && TableView::parse(body, root_loc).is_ok() {
        Ok(Some((body, root_loc)))
    } else {
        Ok(None)
    }
}

struct TableView<'a> {
    buf: &'a [u8],
    table_loc: usize,
    vtable_loc: usize,
    vtable_size: usize,
    table_size: usize,
}

impl<'a> TableView<'a> {
    fn parse(buf: &'a [u8], table_loc: usize) -> Result<Self, String> {
        let vtable_rel = read_i32(buf, table_loc)? as i64;
        let vtable_loc_i64 = (table_loc as i64)
            .checked_sub(vtable_rel)
            .ok_or_else(|| "flatbuffers vtable offset underflow".to_string())?;
        let vtable_loc = usize::try_from(vtable_loc_i64)
            .map_err(|_| "flatbuffers negative vtable offset".to_string())?;

        let vtable_size = read_u16(buf, vtable_loc)? as usize;
        let table_size = read_u16(buf, vtable_loc + 2)? as usize;
        if vtable_size < 4 || !vtable_size.is_multiple_of(2) || vtable_loc + vtable_size > buf.len()
        {
            return Err("flatbuffers vtable size is out of bounds".to_string());
        }
        if table_size < 4 || table_loc + table_size > buf.len() {
            return Err("flatbuffers table size is out of bounds".to_string());
        }
        Ok(Self {
            buf,
            table_loc,
            vtable_loc,
            vtable_size,
            table_size,
        })
    }

    fn slot(&self, vtable_index: u32, byte_size: usize) -> Result<Option<usize>, String> {
        let entry_off = 4_usize
            .checked_add((vtable_index as usize).saturating_mul(2))
            .ok_or_else(|| "flatbuffers vtable slot overflow".to_string())?;
        if entry_off + 2 > self.vtable_size {
            return Ok(None);
        }
        let rel = read_u16(self.buf, self.vtable_loc + entry_off)? as usize;
        if rel == 0 {
            return Ok(None);
        }
        let end = rel
            .checked_add(byte_size)
            .ok_or_else(|| "flatbuffers field end overflow".to_string())?;
        if rel < 4 || end > self.table_size {
            return Err("flatbuffers field offset is outside table bounds".to_string());
        }
        Ok(Some(self.table_loc + rel))
    }

    fn union_slots(
        &self,
        vtable_index: u32,
        tag_size: usize,
    ) -> Result<Option<(usize, usize)>, String> {
        match (
            self.slot(vtable_index, tag_size)?,
            self.slot(vtable_index + 1, 4)?,
        ) {
            (Some(tag_loc), Some(val_loc)) => Ok(Some((tag_loc, val_loc))),
            _ => Ok(None),
        }
    }
}

#[derive(Clone, Copy)]
struct DecoderCtx<'a> {
    decls: &'a Declarations,
    buf: &'a [u8],
}

impl<'a> DecoderCtx<'a> {
    fn decode_table(
        &self,
        table_loc: usize,
        table_idx: DeclarationIndex,
        depth: usize,
    ) -> Result<Value, String> {
        if depth >= MAX_NESTING_DEPTH {
            return Err("flatbuffers nesting depth limit exceeded".to_string());
        }
        let DeclarationKind::Table(table) = &self.decls.get_declaration(table_idx).1.kind else {
            return Err("flatbuffers declaration is not a table".to_string());
        };
        let view = TableView::parse(self.buf, table_loc)?;
        let mut out = Map::with_capacity(table.fields.len());

        for (field_name, field) in &table.fields {
            if field.deprecated {
                continue;
            }
            match &field.type_.kind {
                TypeKind::Union(union_idx) => {
                    let decoded = match view.union_slots(field.vtable_index, 1)? {
                        Some((tag_loc, val_loc)) => {
                            let tag = read_u8(self.buf, tag_loc)?;
                            self.decode_union_value(val_loc, tag, *union_idx, depth + 1)?
                        }
                        None => None,
                    };
                    match decoded {
                        Some(val) => {
                            out.insert(field_name.clone(), val);
                        }
                        None if matches!(field.assign_mode, AssignMode::Required) => {
                            return Err(format!(
                                "flatbuffers missing required field '{field_name}'"
                            ));
                        }
                        None => {}
                    }
                }
                TypeKind::Vector(inner) if matches!(inner.kind, TypeKind::Union(_)) => {
                    if let TypeKind::Union(union_idx) = inner.kind {
                        match view.union_slots(field.vtable_index, 4)? {
                            Some((tags_loc, vals_loc)) => {
                                let list = self.decode_union_vector(
                                    tags_loc,
                                    vals_loc,
                                    union_idx,
                                    depth + 1,
                                )?;
                                out.insert(field_name.clone(), Value::Array(list));
                            }
                            None if matches!(field.assign_mode, AssignMode::Required) => {
                                return Err(format!(
                                    "flatbuffers missing required field '{field_name}'"
                                ));
                            }
                            None => {}
                        }
                    }
                }
                kind => match view.slot(field.vtable_index, field.object_value_size as usize)? {
                    Some(loc) => {
                        let val = self.decode_type_kind(loc, kind, depth + 1)?;
                        out.insert(field_name.clone(), val);
                    }
                    None => match &field.assign_mode {
                        AssignMode::HasDefault(lit) => {
                            out.insert(field_name.clone(), self.literal_to_json(kind, lit));
                        }
                        AssignMode::Required => {
                            return Err(format!(
                                "flatbuffers missing required field '{field_name}'"
                            ));
                        }
                        AssignMode::Optional => {}
                    },
                },
            }
        }

        Ok(Value::Object(out))
    }

    fn decode_type_kind(&self, loc: usize, kind: &TypeKind, depth: usize) -> Result<Value, String> {
        match kind {
            TypeKind::SimpleType(simple) => self.decode_simple_type(loc, *simple, depth),
            TypeKind::String => {
                let str_loc = follow_uoffset(self.buf, loc)?;
                decode_string_at(self.buf, str_loc).map(Value::String)
            }
            TypeKind::Table(idx) => {
                let child_loc = follow_uoffset(self.buf, loc)?;
                self.decode_table(child_loc, *idx, depth)
            }
            TypeKind::Vector(inner) => {
                let vec_loc = follow_uoffset(self.buf, loc)?;
                self.decode_vector(vec_loc, &inner.kind, depth)
            }
            TypeKind::Array(inner, len) => {
                self.decode_elements(loc, &inner.kind, *len as usize, depth)
            }
            TypeKind::Union(_) => Err("unexpected standalone union type".to_string()),
        }
    }

    fn decode_simple_type(
        &self,
        loc: usize,
        simple: SimpleType,
        depth: usize,
    ) -> Result<Value, String> {
        match simple {
            SimpleType::Bool => Ok(Value::Bool(read_u8(self.buf, loc)? != 0)),
            SimpleType::Integer(int_ty) => {
                Ok(int_literal_to_json(read_int(self.buf, loc, int_ty)?))
            }
            SimpleType::Float(float_ty) => {
                Ok(float_literal_to_json(read_float(self.buf, loc, float_ty)?))
            }
            SimpleType::Enum(idx) => {
                let DeclarationKind::Enum(enum_decl) = &self.decls.get_declaration(idx).1.kind
                else {
                    return Err("flatbuffers declaration is not an enum".to_string());
                };
                let raw = read_int(self.buf, loc, enum_decl.type_)?;
                Ok(enum_to_json(enum_decl, raw))
            }
            SimpleType::Struct(idx) => self.decode_struct(loc, idx, depth),
        }
    }

    fn decode_struct(
        &self,
        loc: usize,
        struct_idx: DeclarationIndex,
        depth: usize,
    ) -> Result<Value, String> {
        if depth >= MAX_NESTING_DEPTH {
            return Err("flatbuffers struct nesting depth limit exceeded".to_string());
        }
        let DeclarationKind::Struct(st) = &self.decls.get_declaration(struct_idx).1.kind else {
            return Err("flatbuffers declaration is not a struct".to_string());
        };
        ensure_range(self.buf, loc, st.size as usize)?;
        let mut out = Map::with_capacity(st.fields.len());
        for (name, field) in &st.fields {
            let val =
                self.decode_simple_type(loc + field.offset as usize, field.type_, depth + 1)?;
            out.insert(name.clone(), val);
        }
        Ok(Value::Object(out))
    }

    fn decode_union_value(
        &self,
        offset_loc: usize,
        tag: u8,
        union_idx: DeclarationIndex,
        depth: usize,
    ) -> Result<Option<Value>, String> {
        if tag == 0 {
            return Ok(None);
        }
        let DeclarationKind::Union(union_decl) = &self.decls.get_declaration(union_idx).1.kind
        else {
            return Err("flatbuffers declaration is not a union".to_string());
        };
        let Some((variant_name, variant)) = union_decl.variants.get_index((tag - 1) as usize)
        else {
            return Ok(Some(json!({ "type": format!("Unknown({tag})") })));
        };
        let value = match &variant.type_.kind {
            TypeKind::SimpleType(SimpleType::Struct(idx)) => {
                let target = follow_uoffset(self.buf, offset_loc)?;
                self.decode_struct(target, *idx, depth)?
            }
            other => self.decode_type_kind(offset_loc, other, depth)?,
        };
        Ok(Some(json!({
            "type": variant_name,
            "value": value,
        })))
    }

    fn decode_union_vector(
        &self,
        tags_field_loc: usize,
        vals_field_loc: usize,
        union_idx: DeclarationIndex,
        depth: usize,
    ) -> Result<Vec<Value>, String> {
        let tags_vec_loc = follow_uoffset(self.buf, tags_field_loc)?;
        let vals_vec_loc = follow_uoffset(self.buf, vals_field_loc)?;
        let tag_len = read_u32(self.buf, tags_vec_loc)? as usize;
        let val_len = read_u32(self.buf, vals_vec_loc)? as usize;
        if tag_len != val_len {
            return Err("flatbuffers union vector tag and value lengths differ".to_string());
        }
        ensure_range(self.buf, tags_vec_loc + 4, tag_len)?;
        ensure_range(self.buf, vals_vec_loc + 4, val_len.saturating_mul(4))?;

        let mut items = Vec::with_capacity(val_len);
        for i in 0..val_len {
            let tag = read_u8(self.buf, tags_vec_loc + 4 + i)?;
            let val_offset_loc = vals_vec_loc + 4 + i * 4;
            let entry = self
                .decode_union_value(val_offset_loc, tag, union_idx, depth)?
                .unwrap_or(Value::Null);
            items.push(entry);
        }
        Ok(items)
    }

    fn decode_vector(
        &self,
        vec_loc: usize,
        elem_kind: &TypeKind,
        depth: usize,
    ) -> Result<Value, String> {
        let len = read_u32(self.buf, vec_loc)? as usize;
        let data_start = vec_loc
            .checked_add(4)
            .ok_or_else(|| "flatbuffers vector offset overflow".to_string())?;
        self.decode_elements(data_start, elem_kind, len, depth)
    }

    fn decode_elements(
        &self,
        start: usize,
        elem_kind: &TypeKind,
        len: usize,
        depth: usize,
    ) -> Result<Value, String> {
        let elem_size = self.element_byte_size(elem_kind)?;
        let total_bytes = len
            .checked_mul(elem_size)
            .ok_or_else(|| "flatbuffers element byte size overflow".to_string())?;
        ensure_range(self.buf, start, total_bytes)?;

        let mut items = Vec::with_capacity(len);
        for i in 0..len {
            items.push(self.decode_type_kind(start + i * elem_size, elem_kind, depth)?);
        }
        Ok(Value::Array(items))
    }

    fn element_byte_size(&self, kind: &TypeKind) -> Result<usize, String> {
        match kind {
            TypeKind::Table(_) | TypeKind::Vector(_) | TypeKind::String => Ok(4),
            TypeKind::Array(inner, len) => self
                .element_byte_size(&inner.kind)?
                .checked_mul(*len as usize)
                .ok_or_else(|| "flatbuffers array size overflow".to_string()),
            TypeKind::SimpleType(simple) => match simple {
                SimpleType::Bool => Ok(1),
                SimpleType::Integer(int_ty) => Ok(int_ty.byte_size() as usize),
                SimpleType::Float(FloatType::F32) => Ok(4),
                SimpleType::Float(FloatType::F64) => Ok(8),
                SimpleType::Enum(idx) => {
                    let DeclarationKind::Enum(e) = &self.decls.get_declaration(*idx).1.kind else {
                        return Err("flatbuffers declaration is not an enum".to_string());
                    };
                    Ok(e.type_.byte_size() as usize)
                }
                SimpleType::Struct(idx) => {
                    let DeclarationKind::Struct(st) = &self.decls.get_declaration(*idx).1.kind
                    else {
                        return Err("flatbuffers declaration is not a struct".to_string());
                    };
                    Ok(st.size as usize)
                }
            },
            TypeKind::Union(_) => Err("unsupported element kind union".to_string()),
        }
    }

    fn literal_to_json(&self, kind: &TypeKind, lit: &Literal) -> Value {
        match lit {
            Literal::Bool(v) => Value::Bool(*v),
            Literal::String(v) => Value::String(v.clone()),
            Literal::Int(v) => int_literal_to_json(*v),
            Literal::Float(v) => float_literal_to_json(*v),
            Literal::EnumTag { value, .. } => {
                if let TypeKind::SimpleType(SimpleType::Enum(idx)) = kind
                    && let DeclarationKind::Enum(enum_decl) =
                        &self.decls.get_declaration(*idx).1.kind
                {
                    return enum_to_json(enum_decl, *value);
                }
                int_literal_to_json(*value)
            }
            Literal::Array(items) | Literal::Vector(items) => {
                let elem_kind = match kind {
                    TypeKind::Array(inner, _) | TypeKind::Vector(inner) => &inner.kind,
                    other => other,
                };
                Value::Array(
                    items
                        .iter()
                        .map(|item| self.literal_to_json(elem_kind, item))
                        .collect(),
                )
            }
        }
    }
}

fn decode_string_at(buf: &[u8], str_loc: usize) -> Result<String, String> {
    let len = read_u32(buf, str_loc)? as usize;
    let data_start = str_loc
        .checked_add(4)
        .ok_or_else(|| "flatbuffers string offset overflow".to_string())?;
    let slice = read_slice(buf, data_start, len)?;
    Ok(String::from_utf8_lossy(slice).into_owned())
}

fn follow_uoffset(buf: &[u8], loc: usize) -> Result<usize, String> {
    let rel = read_u32(buf, loc)? as usize;
    if rel == 0 {
        return Err("flatbuffers zero offset".to_string());
    }
    let target = loc
        .checked_add(rel)
        .ok_or_else(|| "flatbuffers offset overflow".to_string())?;
    if target >= buf.len() {
        return Err("flatbuffers offset points outside buffer".to_string());
    }
    Ok(target)
}

fn enum_to_json(enum_decl: &Enum, raw: IntegerLiteral) -> Value {
    if let Some(variant) = enum_decl.variants.get(&raw) {
        Value::String(variant.name.clone())
    } else {
        int_literal_to_json(raw)
    }
}

fn int_literal_to_json(val: IntegerLiteral) -> Value {
    match val {
        IntegerLiteral::U8(v) => Value::from(v),
        IntegerLiteral::I8(v) => Value::from(v),
        IntegerLiteral::U16(v) => Value::from(v),
        IntegerLiteral::I16(v) => Value::from(v),
        IntegerLiteral::U32(v) => Value::from(v),
        IntegerLiteral::I32(v) => Value::from(v),
        IntegerLiteral::U64(v) => Value::from(v),
        IntegerLiteral::I64(v) => Value::from(v),
    }
}

fn float_literal_to_json(val: FloatLiteral) -> Value {
    let f = match val {
        FloatLiteral::F32(v) => f64::from(v),
        FloatLiteral::F64(v) => v,
    };
    Number::from_f64(f).map_or(Value::Null, Value::Number)
}

fn ensure_range(buf: &[u8], start: usize, len: usize) -> Result<(), String> {
    let end = start
        .checked_add(len)
        .ok_or_else(|| "flatbuffers range overflow".to_string())?;
    if end > buf.len() {
        return Err("flatbuffers unexpected end of buffer".to_string());
    }
    Ok(())
}

fn read_slice(buf: &[u8], start: usize, len: usize) -> Result<&[u8], String> {
    ensure_range(buf, start, len)?;
    Ok(&buf[start..start + len])
}

fn read_array<const N: usize>(buf: &[u8], loc: usize) -> Result<[u8; N], String> {
    read_slice(buf, loc, N)?
        .try_into()
        .map_err(|_| "flatbuffers unexpected end of buffer".to_string())
}

fn read_u8(buf: &[u8], loc: usize) -> Result<u8, String> {
    buf.get(loc)
        .copied()
        .ok_or_else(|| "flatbuffers unexpected end of buffer".to_string())
}

fn read_u16(buf: &[u8], loc: usize) -> Result<u16, String> {
    Ok(u16::from_le_bytes(read_array(buf, loc)?))
}

fn read_u32(buf: &[u8], loc: usize) -> Result<u32, String> {
    Ok(u32::from_le_bytes(read_array(buf, loc)?))
}

fn read_i32(buf: &[u8], loc: usize) -> Result<i32, String> {
    Ok(i32::from_le_bytes(read_array(buf, loc)?))
}

fn read_int(buf: &[u8], loc: usize, ty: IntegerType) -> Result<IntegerLiteral, String> {
    Ok(match ty {
        IntegerType::U8 => IntegerLiteral::U8(read_u8(buf, loc)?),
        IntegerType::I8 => IntegerLiteral::I8(read_u8(buf, loc)? as i8),
        IntegerType::U16 => IntegerLiteral::U16(u16::from_le_bytes(read_array(buf, loc)?)),
        IntegerType::I16 => IntegerLiteral::I16(i16::from_le_bytes(read_array(buf, loc)?)),
        IntegerType::U32 => IntegerLiteral::U32(u32::from_le_bytes(read_array(buf, loc)?)),
        IntegerType::I32 => IntegerLiteral::I32(i32::from_le_bytes(read_array(buf, loc)?)),
        IntegerType::U64 => IntegerLiteral::U64(u64::from_le_bytes(read_array(buf, loc)?)),
        IntegerType::I64 => IntegerLiteral::I64(i64::from_le_bytes(read_array(buf, loc)?)),
    })
}

fn read_float(buf: &[u8], loc: usize, ty: FloatType) -> Result<FloatLiteral, String> {
    Ok(match ty {
        FloatType::F32 => FloatLiteral::F32(f32::from_le_bytes(read_array(buf, loc)?)),
        FloatType::F64 => FloatLiteral::F64(f64::from_le_bytes(read_array(buf, loc)?)),
    })
}
