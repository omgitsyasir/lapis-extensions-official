//! Launch actions delivered by a friend. Only a fixed set of members survives validation.

use serde::Serialize;
use serde_json::Value;

use crate::paths::{check_relative, has_control};

/// At most this many actions per offer.
pub const MAX_ACTIONS: usize = 16;
const MAX_NAME: usize = 128;
const MAX_PATH: usize = 512;
const MAX_ARGS: usize = 16;
const MAX_ARG: usize = 512;
const MAX_TAG: usize = 64;

/// A validated action, serialized in the shape of `acquire` `content.actions`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Action {
    pub name: String,
    pub executable: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arguments: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub working_dir: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_primary: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub os: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arch: Option<String>,
}

fn string(object: &serde_json::Map<String, Value>, key: &str) -> Result<Option<String>, String> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(format!("action {key} must be a string")),
    }
}

fn sized(value: String, key: &str, min: usize, max: usize) -> Result<String, String> {
    let len = value.chars().count();
    if len < min || len > max {
        return Err(format!("action {key} must be {min} to {max} characters"));
    }
    if has_control(&value) {
        return Err(format!("action {key} has a control character"));
    }
    Ok(value)
}

fn path(value: String, key: &str) -> Result<String, String> {
    let value = sized(value, key, 1, MAX_PATH)?;
    check_relative(&value).map_err(|why| format!("action {key} is not a safe path: {why}"))?;
    Ok(value)
}

fn parse_action(value: &Value) -> Result<Action, String> {
    let object = value.as_object().ok_or("action must be an object")?;
    let name = string(object, "name")?.ok_or("action needs a name")?;
    let executable = string(object, "executable")?.ok_or("action needs an executable")?;
    let working_dir = match string(object, "workingDir")? {
        None => None,
        Some(dir) if dir.is_empty() || dir == "." => None,
        Some(dir) => Some(path(dir, "workingDir")?),
    };
    let arguments = match object.get("arguments") {
        None | Some(Value::Null) => None,
        Some(Value::Array(items)) => {
            if items.len() > MAX_ARGS {
                return Err("too many action arguments".to_owned());
            }
            let mut out = Vec::new();
            for item in items {
                let arg = item.as_str().ok_or("action argument must be a string")?;
                out.push(sized(arg.to_owned(), "argument", 0, MAX_ARG)?);
            }
            Some(out)
        }
        Some(_) => return Err("action arguments must be an array".to_owned()),
    };
    let is_primary = match object.get("isPrimary") {
        None | Some(Value::Null) => None,
        Some(Value::Bool(b)) => Some(*b),
        Some(_) => return Err("action isPrimary must be a boolean".to_owned()),
    };
    let os = match object.get("os") {
        None | Some(Value::Null) => None,
        Some(Value::Array(items)) => {
            let mut out = Vec::new();
            for item in items {
                match item.as_str() {
                    Some(s @ ("windows" | "linux" | "macos")) => out.push(s.to_owned()),
                    _ => return Err("action os must be windows, linux or macos".to_owned()),
                }
            }
            Some(out)
        }
        Some(_) => return Err("action os must be an array".to_owned()),
    };
    let tag = |key: &str| -> Result<Option<String>, String> {
        string(object, key)?
            .map(|v| sized(v, key, 0, MAX_TAG))
            .transpose()
    };
    Ok(Action {
        name: sized(name, "name", 1, MAX_NAME)?,
        executable: path(executable, "executable")?,
        arguments,
        working_dir,
        is_primary,
        os,
        id: tag("id")?,
        kind: tag("kind")?,
        arch: tag("arch")?,
    })
}

/// Validates the whole list; any violation rejects it.
pub fn validate_actions(values: &[Value]) -> Result<Vec<Action>, String> {
    if values.len() > MAX_ACTIONS {
        return Err(format!("more than {MAX_ACTIONS} actions"));
    }
    values.iter().map(parse_action).collect()
}
