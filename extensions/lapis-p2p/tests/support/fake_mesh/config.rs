//! The path-patch subset of `v1.config.get`, `v1.config.set` and `v1.config.unset`: dotted
//! paths and RFC 6901 pointers, `-` appends to arrays, missing maps are created on set.
//! `v1.config.replace` is not implemented (-32601).

use serde_json::{Map, Value};

use super::{err, strict, text, MeshState, Res};

/// Splits a dotted path or a JSON pointer.
pub fn segments(path: &str) -> Vec<String> {
    match path.strip_prefix('/') {
        Some(pointer) => pointer
            .split('/')
            .map(|s| s.replace("~1", "/").replace("~0", "~"))
            .collect(),
        None => path.split('.').map(str::to_owned).collect(),
    }
}

fn not_found(path: &str) -> super::RpcError {
    err(-32602, format!("config path not found: {path}"))
}

fn child<'a>(v: &'a Value, seg: &str) -> Option<&'a Value> {
    match v {
        Value::Object(m) => m.get(seg),
        Value::Array(a) => a.get(seg.parse::<usize>().ok()?),
        _ => None,
    }
}

pub fn get(root: &Value, path: &str) -> Option<Value> {
    segments(path)
        .iter()
        .try_fold(root, |v, seg| child(v, seg))
        .cloned()
}

fn set_in(v: &mut Value, segs: &[String], value: Value) -> bool {
    let Some((first, rest)) = segs.split_first() else {
        *v = value;
        return true;
    };
    match v {
        Value::Object(m) => {
            if rest.is_empty() {
                m.insert(first.clone(), value);
                return true;
            }
            let next = m
                .entry(first.clone())
                .or_insert_with(|| Value::Object(Map::new()));
            set_in(next, rest, value)
        }
        Value::Array(a) if first == "-" && rest.is_empty() => {
            a.push(value);
            true
        }
        Value::Array(a) => match first.parse::<usize>().ok().and_then(|i| a.get_mut(i)) {
            Some(next) => set_in(next, rest, value),
            None => false,
        },
        _ => false,
    }
}

fn unset_in(v: &mut Value, segs: &[String]) -> bool {
    let Some((last, parents)) = segs.split_last() else {
        return false;
    };
    let mut cur = v;
    for seg in parents {
        cur = match cur {
            Value::Object(m) => match m.get_mut(seg) {
                Some(next) => next,
                None => return false,
            },
            _ => return false,
        };
    }
    match cur {
        Value::Object(m) => m.remove(last).is_some(),
        Value::Array(a) => match last.parse::<usize>() {
            Ok(i) if i < a.len() => {
                a.remove(i);
                true
            }
            _ => false,
        },
        _ => false,
    }
}

fn is_label(s: &str) -> bool {
    let b = s.as_bytes();
    (1..=63).contains(&b.len())
        && b.iter()
            .all(|c| matches!(c, b'a'..=b'z' | b'0'..=b'9' | b'-'))
        && b[0] != b'-'
        && b[b.len() - 1] != b'-'
}

/// The daemon's share validation: label names, unique, absolute paths.
fn validate(config: &Value) -> Result<(), String> {
    let mut names = Vec::new();
    for share in config["shares"].as_array().into_iter().flatten() {
        let name = share["name"].as_str().unwrap_or_default();
        if !is_label(name) || names.contains(&name) {
            return Err(format!("invalid or duplicate share name {name:?}"));
        }
        let path = share["path"].as_str().unwrap_or_default();
        if !std::path::Path::new(path).is_absolute() {
            return Err(format!("share {name} path must be absolute"));
        }
        names.push(name);
    }
    Ok(())
}

pub fn handle(st: &mut MeshState, caller: &str, method: &str, params: &Value) -> Res {
    let config = &mut st.dev(caller).config;
    match method {
        "v1.config.get" => {
            strict(params, &["path"])?;
            match params.get("path").and_then(Value::as_str) {
                None => Ok(config.clone()),
                Some(path) => get(config, path).ok_or_else(|| not_found(path)),
            }
        }
        "v1.config.set" => {
            strict(params, &["path", "value"])?;
            let path = text(params, "path")?;
            let mut next = config.clone();
            if !set_in(&mut next, &segments(path), params["value"].clone()) {
                return Err(not_found(path));
            }
            validate(&next).map_err(|m| err(-32602, m))?;
            *config = next;
            Ok(serde_json::json!({"ok": true}))
        }
        "v1.config.unset" => {
            strict(params, &["path"])?;
            let path = text(params, "path")?;
            if !unset_in(config, &segments(path)) {
                return Err(not_found(path));
            }
            Ok(serde_json::json!({"ok": true}))
        }
        other => Err(err(-32601, format!("method not found: {other}"))),
    }
}
