//! The tools: one per command of Studio's registry ([`crate::registry::COMMANDS`]), named by the command with an
//! underscore for each dot (`race_set` runs `race.set`). The input schema of each comes from the command's
//! argument fields, the same ones the command line's flags and `schema export` use, so a new command is a tool
//! without code here.
//!
//! Which commands are tools is decided in one place, [`exposure`]: reads are always tools; edits (one undo step
//! each) are tools when the server runs with `--write`; the commands that make files outside the mod's own
//! documents or cannot be undone (exports, new mods, deleting a run, watching files) are not tools.

use serde_json::{Map, Value, json};

use crate::registry;
use crate::registry::{Command, CommandKind};
use ob_asset_format::fields::{Req, Ty};

/// The arguments that name a file or folder: each must lie inside the open mod ([`super::Server::guard`]).
pub const PATH_ARGS: &[&str] = &["file", "from", "to", "pack", "maps", "folder"];

/// Whether, and when, a command is a tool.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exposure {
    /// Always.
    Read,
    /// Only with `--write`.
    Write,
    /// Never: it writes outside the mod's documents, cannot be undone or does not end.
    Never,
}

/// The exposure of `cmd`: the whole policy of what an agent may do.
pub fn exposure(cmd: &Command) -> Exposure {
    // A pasted line is the user's to run; an agent has each edit as its own tool.
    if cmd.name == "script.run" {
        return Exposure::Never;
    }
    match cmd.kind {
        CommandKind::Read => Exposure::Read,
        CommandKind::Edit => Exposure::Write,
        CommandKind::Run | CommandKind::Destructive => Exposure::Never,
    }
}

/// The tool's name for a command.
pub fn tool_name(cmd: &Command) -> String {
    cmd.name.replace('.', "_")
}

/// The command a tool name stands for.
pub fn command_of_tool(name: &str) -> Option<&'static Command> {
    registry::COMMANDS.iter().find(|c| tool_name(c) == name)
}

fn number() -> Value {
    json!({ "type": "number" })
}

/// The JSON schema of one argument's type.
pub fn type_schema(ty: &Ty, key: &str) -> Value {
    let name = registry::type_name(ty);
    match name.as_str() {
        "vec3" => return json!({ "type": "array", "items": number(), "minItems": 3, "maxItems": 3 }),
        "vec2" => return json!({ "type": "array", "items": number(), "minItems": 2, "maxItems": 2 }),
        "mat3" => {
            let row = json!({ "type": "array", "items": number(), "minItems": 3, "maxItems": 3 });
            return json!({ "type": "array", "items": row, "minItems": 3, "maxItems": 3 });
        }
        "json" => return json!({}),
        _ => {}
    }
    if key == "key" && name == "text" {
        // A prop's key: `added:<id>`, or an original prop's key as an object.
        return json!({ "oneOf": [{ "type": "string" }, { "type": "object" }] });
    }
    match ty {
        Ty::Bool => json!({ "type": "boolean" }),
        Ty::Int { min, max } => json!({ "type": "integer", "minimum": min, "maximum": max }),
        Ty::Const(n) => json!({ "type": "integer", "const": n }),
        Ty::F32 => number(),
        Ty::F32In { min, max, .. } => json!({ "type": "number", "minimum": min, "maximum": max }),
        Ty::Str { min, max, .. } => {
            let mut s = json!({ "type": "string" });
            if *min > 0 {
                s["minLength"] = json!(min);
            }
            if *max != usize::MAX {
                s["maxLength"] = json!(max);
            }
            s
        }
        Ty::Enum(words) => json!({ "type": "string", "enum": words }),
        Ty::Def(_, inner) | Ty::Local(_, inner) | Ty::Ref(_, inner) => type_schema(inner, key),
        Ty::Array { item, min, max, .. } => {
            let mut s = json!({ "type": "array", "items": type_schema(item, "") });
            if *min > 0 {
                s["minItems"] = json!(min);
            }
            if let Some(m) = max {
                s["maxItems"] = json!(m);
            }
            s
        }
        Ty::Map { .. } | Ty::Table(_) | Ty::Extras => json!({ "type": "object" }),
        Ty::Either(..) => json!({}),
    }
}

/// The input schema of a command's tool.
pub fn input_schema(cmd: &Command) -> Value {
    let mut props = Map::new();
    let mut required = Vec::new();
    for f in cmd.args {
        let mut s = type_schema(&f.ty, f.key);
        if let Some(o) = s.as_object_mut() {
            o.insert("description".into(), json!(f.label));
        }
        props.insert(f.key.to_string(), s);
        if matches!(f.req, Req::Yes | Req::YesAs(_)) {
            required.push(json!(f.key));
        }
    }
    props.insert(
        "region".into(),
        json!({ "type": "string", "description": "The region the mod is edited on (default L4RA)" }),
    );
    if cmd.kind == CommandKind::Edit {
        props.insert(
            "dry_run".into(),
            json!({ "type": "boolean", "description": "Show what the edit would change and change nothing" }),
        );
    }
    json!({ "type": "object", "properties": props, "required": required, "additionalProperties": false })
}

/// The tool's description for the agent.
pub fn description(cmd: &Command) -> String {
    let how = match cmd.kind {
        CommandKind::Read => "Reads only.".to_string(),
        _ => "Edits the open mod as one undo step, checked like the same edit in Studio.".to_string(),
    };
    format!("{}. {how} Command: {}.", cmd.summary.trim_end_matches('.'), cmd.name.replace('.', " "))
}

/// The tool's entry in `tools/list`.
pub fn descriptor(cmd: &Command) -> Value {
    json!({
        "name": tool_name(cmd),
        "title": cmd.name.replace('.', " "),
        "description": description(cmd),
        "inputSchema": input_schema(cmd),
        "annotations": {
            "readOnlyHint": cmd.kind == CommandKind::Read,
            "destructiveHint": false,
            "openWorldHint": false,
        },
    })
}

/// One argument's value as the command line's flag text (`--flag=text`): text as it is, numbers and yes/no as
/// words, lists and objects as JSON.
pub fn flag_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}
