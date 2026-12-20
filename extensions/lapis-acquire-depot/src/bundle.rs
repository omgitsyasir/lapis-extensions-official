//! Manifest bundle parsing: `.lua` keys/tokens, `key.vdf` keys and `<depot>_<manifest>.manifest`
//! blobs from an in-memory ZIP bundle, ported from `lapis-depot` (Go reference).

use std::collections::HashMap;
use std::io::Read as _;

use regex::Regex;

const LUA_KEYS_PATTERN: &str =
    r#"(?i)addappid\s*\(\s*(\d+)\s*,\s*\d+\s*,\s*["']([0-9a-fA-F]{64})["']"#;
const LUA_TOKENS_PATTERN: &str = r#"(?i)addtoken\s*\(\s*(\d+)\s*,\s*(?:"([^"]*)"|'([^']*)')"#;
const MANIFEST_FILE_PATTERN: &str = r"^(\d+)_(\d+)\.manifest$";

/// One `<depotId>_<manifestId>.manifest` entry found inside a bundle ZIP.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestBlob {
    pub depot_id: u32,
    pub manifest_id: String,
    pub file_name: String,
    pub data: Vec<u8>,
}

/// Everything extracted from a manifest bundle ZIP: keys, tokens, manifests and source name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Bundle {
    pub keys: HashMap<u32, [u8; 32]>,
    pub app_tokens: HashMap<u32, String>,
    pub manifests: Vec<ManifestBlob>,
    pub source_name: String,
}

/// Extracts `.lua` keys/tokens, `key.vdf` keys and manifest blobs from an in-memory ZIP bundle.
pub fn parse_zip_bundle(zip_bytes: &[u8], source_name: &str) -> Result<Bundle, String> {
    let mut bundle = Bundle {
        source_name: source_name.to_owned(),
        ..Bundle::default()
    };
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(zip_bytes))
        .map_err(|err| format!("invalid zip archive: {err}"))?;
    let manifest_re = build_regex(MANIFEST_FILE_PATTERN)?;

    for index in 0..archive.len() {
        let entry_name = match archive.by_index_data(index) {
            Ok(meta) if !meta.is_dir() => String::from_utf8_lossy(meta.name_raw()).into_owned(),
            Ok(_) => continue,
            Err(err) => return Err(format!("failed opening zip entry {index}: {err}")),
        };
        let mut entry = archive
            .by_index(index)
            .map_err(|err| format!("failed opening zip entry {entry_name}: {err}"))?;
        let mut content = Vec::new();
        entry
            .read_to_end(&mut content)
            .map_err(|err| format!("failed reading zip entry {entry_name}: {err}"))?;

        let base_name = base_name_of(&entry_name);
        let lower_name = base_name.to_lowercase();
        if lower_name.ends_with(".lua") {
            let text = entry_text(&content);
            let lua_keys = parse_lua_keys(&text)
                .map_err(|err| format!("failed parsing {base_name}: {err}"))?;
            merge_keys(&mut bundle.keys, &lua_keys);
            bundle.app_tokens.extend(parse_lua_tokens(&text));
        } else if lower_name == "key.vdf" {
            let text = entry_text(&content);
            let vdf_keys =
                parse_key_vdf(&text).map_err(|err| format!("failed parsing {base_name}: {err}"))?;
            merge_keys(&mut bundle.keys, &vdf_keys);
        } else if let Some(caps) = manifest_re.captures(&lower_name) {
            let Some((depot_cap, manifest_cap)) = caps.get(1).zip(caps.get(2)) else {
                continue;
            };
            let Ok(depot_id) = depot_cap.as_str().parse::<u32>() else {
                continue;
            };
            bundle.manifests.push(ManifestBlob {
                depot_id,
                manifest_id: manifest_cap.as_str().to_owned(),
                file_name: base_name.to_owned(),
                data: content,
            });
        }
    }
    Ok(bundle)
}

/// Extracts `addappid(depotId, ..., "<64-hex-key>")` entries from a `.lua` script.
pub fn parse_lua_keys(lua_text: &str) -> Result<HashMap<u32, [u8; 32]>, String> {
    let mut keys = HashMap::new();
    let re = build_regex(LUA_KEYS_PATTERN)?;
    for caps in re.captures_iter(lua_text) {
        let Some((id_cap, key_cap)) = caps.get(1).zip(caps.get(2)) else {
            continue;
        };
        let Ok(depot_id) = id_cap.as_str().parse::<u32>() else {
            continue;
        };
        let Some(key) = decode_hex_key(key_cap.as_str().as_bytes()) else {
            return Err(format!("invalid AES key for depot {depot_id}"));
        };
        keys.insert(depot_id, key);
    }
    Ok(keys)
}

/// Extracts `addtoken(appId, "token")` entries (double or single quotes) from a `.lua` script.
pub fn parse_lua_tokens(lua_text: &str) -> HashMap<u32, String> {
    let mut tokens = HashMap::new();
    let Ok(re) = build_regex(LUA_TOKENS_PATTERN) else {
        return tokens;
    };
    for caps in re.captures_iter(lua_text) {
        let Some(app_id) = caps.get(1).and_then(|cap| cap.as_str().parse::<u32>().ok()) else {
            continue;
        };
        let token = caps.get(2).or(caps.get(3)).map_or("", |cap| cap.as_str());
        if token.is_empty() {
            continue;
        }
        tokens.insert(app_id, token.to_owned());
    }
    tokens
}

/// Parses a SteamTools `key.vdf`: numeric depot blocks with a `DecryptionKey` 64-char hex key.
pub fn parse_key_vdf(vdf_text: &str) -> Result<HashMap<u32, [u8; 32]>, String> {
    let mut keys = HashMap::new();
    let mut stack: Vec<String> = Vec::new();
    let mut pending: Option<String> = None;

    for tok in tokenize_vdf(vdf_text) {
        match tok {
            VdfToken::OpenBrace => stack.push(pending.take().unwrap_or_default()),
            VdfToken::CloseBrace => {
                pending = None;
                stack.pop();
            }
            VdfToken::Str(val) => {
                let Some(key) = pending.take() else {
                    pending = Some(val);
                    continue;
                };
                let Some(depot_id) = stack.last().and_then(|top| top.trim().parse::<u32>().ok())
                else {
                    continue;
                };
                if !key.eq_ignore_ascii_case("DecryptionKey") {
                    continue;
                }
                let val = val.trim();
                if val.len() == 64 {
                    let Some(key) = decode_hex_key(val.as_bytes()) else {
                        return Err(format!("invalid AES key for depot {depot_id}"));
                    };
                    keys.insert(depot_id, key);
                }
            }
        }
    }
    Ok(keys)
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum VdfToken {
    Str(String),
    OpenBrace,
    CloseBrace,
}

/// Tokenizes VDF text (quoted strings with `\"` / `\\` escapes, `//` comments, braces, unquoted
/// tokens), a byte-for-byte port of the Go `tokenizeVDF`.
fn tokenize_vdf(input: &str) -> Vec<VdfToken> {
    let bytes = input.as_bytes();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        match c {
            b' ' | b'\t' | b'\r' | b'\n' => i += 1,
            b'/' if bytes.get(i + 1) == Some(&b'/') => {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            b'{' => {
                tokens.push(VdfToken::OpenBrace);
                i += 1;
            }
            b'}' => {
                tokens.push(VdfToken::CloseBrace);
                i += 1;
            }
            b'"' => {
                i += 1;
                let mut val = Vec::new();
                while i < bytes.len() && bytes[i] != b'"' {
                    let esc = bytes[i] == b'\\' && matches!(bytes.get(i + 1), Some(b'"' | b'\\'));
                    val.push(if esc { bytes[i + 1] } else { bytes[i] });
                    i += if esc { 2 } else { 1 };
                }
                i = (i + 1).min(bytes.len());
                tokens.push(VdfToken::Str(String::from_utf8_lossy(&val).into_owned()));
            }
            _ => {
                let start = i;
                while i < bytes.len()
                    && !matches!(bytes[i], b' ' | b'\t' | b'\r' | b'\n' | b'{' | b'}' | b'"')
                    && !(bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'/'))
                {
                    i += 1;
                }
                let text = String::from_utf8_lossy(&bytes[start..i]).into_owned();
                tokens.push(VdfToken::Str(text));
            }
        }
    }
    tokens
}

/// Parses a `depot.keys` file: `<depotId>;<64-hex-key>` lines; blanks and comments are skipped.
pub fn parse_depot_keys(raw: &str) -> HashMap<u32, [u8; 32]> {
    let mut keys = HashMap::new();
    for line in raw.split('\n') {
        let line = line.trim();
        if line.is_empty() || line.starts_with(['#', ';']) || line.starts_with("//") {
            continue;
        }
        let Some((id_part, key_part)) = line.split_once(';') else {
            continue;
        };
        let Ok(depot_id) = id_part.trim().parse::<u32>() else {
            continue;
        };
        if let Some(key) = decode_hex_key(key_part.trim().as_bytes()) {
            keys.insert(depot_id, key);
        }
    }
    keys
}

/// Formats keys as `<depotId>;<UPPERCASE-64-HEX>` lines sorted by depot id ascending.
pub fn format_depot_keys(keys: &HashMap<u32, [u8; 32]>) -> String {
    let mut ids: Vec<u32> = keys.keys().copied().collect();
    ids.sort_unstable();
    let mut out = String::new();
    for id in ids {
        if let Some(key) = keys.get(&id) {
            out.push_str(&format!("{id};{}\n", hex_key(key).to_uppercase()));
        }
    }
    out
}

/// Inserts copies of every `src` key into `dst`, overwriting existing depot entries.
pub fn merge_keys(dst: &mut HashMap<u32, [u8; 32]>, src: &HashMap<u32, [u8; 32]>) {
    for (depot_id, key) in src {
        dst.insert(*depot_id, *key);
    }
}

/// Lowercase 64-char hex representation of a 32-byte AES key.
pub fn hex_key(bytes: &[u8; 32]) -> String {
    const HEX_CHARS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for byte in bytes {
        out.push(char::from(HEX_CHARS[usize::from(byte >> 4)]));
        out.push(char::from(HEX_CHARS[usize::from(byte & 0x0f)]));
    }
    out
}

fn build_regex(pattern: &str) -> Result<Regex, String> {
    Regex::new(pattern).map_err(|err| format!("invalid regex {pattern}: {err}"))
}

/// Entry bytes as text; invalid UTF-8 is replaced (Go kept raw bytes, which no pattern matches).
fn entry_text(content: &[u8]) -> String {
    match std::str::from_utf8(content) {
        Ok(text) => text.to_owned(),
        Err(_) => String::from_utf8_lossy(content).into_owned(),
    }
}

/// Last path element of a zip entry name, treating `\` as a separator (Go's `path.Base`).
fn base_name_of(full_name: &str) -> String {
    let normalized = full_name.replace('\\', "/");
    let trimmed = normalized.trim_end_matches('/');
    trimmed.rsplit('/').next().unwrap_or(trimmed).to_owned()
}

fn decode_hex_key(raw: &[u8]) -> Option<[u8; 32]> {
    if raw.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (slot, pair) in out.iter_mut().zip(raw.chunks(2)) {
        *slot = (hex_nibble(pair[0])? << 4) | hex_nibble(pair[1])?;
    }
    Some(out)
}

fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
#[path = "bundle_tests.rs"]
mod tests;
