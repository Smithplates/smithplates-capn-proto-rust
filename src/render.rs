use std::fmt::Write;

use anyhow::{Result, ensure};
use smithplates_capn_proto_core::{Field, Kind, Plan, Presence};

pub fn model(plan: &Plan) -> Result<String> {
    let name = plan.name();
    let module = snake_case(name)?;
    ensure!(
        !matches!(
            name,
            "String" | "Vec" | "Option" | "Result" | "Error" | "Some" | "None" | "Ok" | "Err"
        ),
        "reserved Rust type name {name}"
    );

    let mut fields = String::new();
    let mut lengths = String::new();
    let mut setters = String::new();
    let mut guards = String::new();
    let mut getters = String::new();
    for field in plan.fields() {
        let id = snake_case(&field.name)?;
        let ty = rust_type(field.kind);
        let optional = field.presence == Presence::Optional;
        if optional {
            writeln!(fields, "    pub {id}: Option<{ty}>,")?;
        } else {
            writeln!(fields, "    pub {id}: {ty},")?;
        }
        if matches!(field.kind, Kind::Text | Kind::Data) {
            if optional {
                writeln!(
                    lengths,
                    "        value.{id}.as_ref().map_or(0, {ty}::len),",
                    ty = if field.kind == Kind::Text {
                        "String"
                    } else {
                        "Vec"
                    }
                )?;
            } else {
                writeln!(lengths, "        value.{id}.len(),")?;
            }
        }
        if optional {
            let access = if field.wrapped() { "" } else { ".as_deref()" };
            writeln!(setters, "    if let Some(v) = value.{id}{access} {{")?;
            writeln!(setters, "        {}", setter(field, &id, "v"))?;
            writeln!(setters, "    }}")?;
        } else {
            let access = match field.kind {
                Kind::Text => ".as_str()",
                Kind::Data => ".as_slice()",
                _ => "",
            };
            let value = format!("value.{id}{access}");
            writeln!(setters, "    {}", setter(field, &id, &value))?;
        }
        if field.presence == Presence::Required {
            writeln!(
                guards,
                "    if !root.has_{id}() {{\n        return Err(capnp::Error::failed(\"missing {name}.{}\".into()));\n    }}",
                field.name,
            )?;
        }
        let suffix = match field.kind {
            Kind::Text => "?.to_str()?.to_owned()",
            Kind::Data => "?.to_vec()",
            _ if field.wrapped() => "?.get_value()",
            _ => "",
        };
        let getter = format!("root.get_{id}(){suffix}");
        if optional {
            writeln!(
                getters,
                "        {id}: if root.has_{id}() {{\n            Some({getter})\n        }} else {{\n            None\n        }},"
            )?;
        } else {
            writeln!(getters, "        {id}: {getter},")?;
        }
    }

    let budget = if lengths.is_empty() {
        String::new()
    } else {
        format!(
            "    let lengths = [\n{lengths}    ];\n    crate::check_size(lengths.into_iter().fold(0, usize::saturating_add))?;\n"
        )
    };
    Ok(format!(
        r#"use crate::wire_capnp::{module} as wire;

#[derive(Clone, Debug, PartialEq)]
pub struct {name} {{
{fields}}}

/// Encode exactly one unpacked, stream-framed message.
pub fn encode(value: &{name}) -> capnp::Result<Vec<u8>> {{
{budget}    let mut message = capnp::message::Builder::new_default();
    let mut root = message.init_root::<wire::Builder<'_>>();
{setters}    crate::serialize_message(&message)
}}

/// Reject incomplete frames, trailing bytes and missing required fields.
pub fn decode(bytes: &[u8]) -> capnp::Result<{name}> {{
    let message = crate::parse_message(bytes)?;
    let root = message.get_root::<wire::Reader<'_>>()?;
{guards}    Ok({name} {{
{getters}    }})
}}
"#
    ))
}

fn setter(field: &Field, id: &str, value: &str) -> String {
    if field.wrapped() {
        format!("root.reborrow().init_{id}().set_value({value});")
    } else {
        format!("root.set_{id}({value});")
    }
}

fn rust_type(kind: Kind) -> &'static str {
    match kind {
        Kind::Bool => "bool",
        Kind::Int8 => "i8",
        Kind::Int16 => "i16",
        Kind::Int32 => "i32",
        Kind::Int64 => "i64",
        Kind::Float32 => "f32",
        Kind::Float64 => "f64",
        Kind::Text => "String",
        Kind::Data => "Vec<u8>",
    }
}

// Match capnpc: every interior capital starts a new word, including acronyms.
fn snake_case(name: &str) -> Result<String> {
    let mut id = String::new();
    for c in name.chars() {
        if c.is_ascii_uppercase() && !id.is_empty() {
            id.push('_');
        }
        id.push(c.to_ascii_lowercase());
    }
    // Includes module names specially escaped by capnpc.
    const RESERVED: &[&str] = &[
        "abstract", "alignof", "as", "async", "await", "be", "become", "box", "break", "const",
        "continue", "crate", "do", "dyn", "else", "enum", "extern", "false", "final", "fn", "for",
        "gen", "if", "impl", "in", "let", "loop", "macro", "match", "mod", "move", "mut",
        "offsetof", "once", "override", "priv", "proc", "pub", "pure", "ref", "return", "self",
        "sizeof", "static", "struct", "super", "trait", "true", "try", "type", "typeof", "unsafe",
        "unsized", "use", "virtual", "where", "while", "yield",
    ];
    ensure!(
        !RESERVED.contains(&id.as_str()),
        "reserved Rust name {name}"
    );
    Ok(id)
}
