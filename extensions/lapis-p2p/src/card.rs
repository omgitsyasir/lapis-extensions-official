//! Offer card parsing and validation (DESIGN section 5c and 6).

use serde_json::{Map, Value};

use crate::actions::{validate_actions, Action};
use crate::paths::has_control;
use crate::share::{extension_share, game_share, is_hex64, is_tree_hash};

/// The largest card accepted.
pub const OFFER_FILE_MAX: usize = 65536;

/// A validated game card.
#[derive(Debug, Clone, PartialEq)]
pub struct GameCard {
    pub share: String,
    pub tree_hash: String,
    pub canonical_id: String,
    pub title: String,
    pub size_bytes: u64,
    pub file_count: u64,
    pub actions: Vec<Action>,
    /// Only the optional string members that were well formed; `None` when dropped.
    pub version: Option<Value>,
}

/// A validated extension card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtensionCard {
    pub share: String,
    pub id: String,
    pub version: String,
    pub platform: String,
    pub blake3: String,
    pub size_bytes: u64,
}

/// A validated card.
#[derive(Debug, Clone, PartialEq)]
pub enum Card {
    Game(GameCard),
    Extension(ExtensionCard),
}

/// The share named by `lapis-offer-<share>.json`, if the file name has exactly that form.
pub fn offer_file_share(file_name: &str) -> Option<&str> {
    let share = file_name
        .strip_prefix("lapis-offer-")?
        .strip_suffix(".json")?;
    if let Some(hex) = share.strip_prefix("t-") {
        let ok = hex.len() == 40 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
        return ok.then_some(share);
    }
    let rest = share.strip_prefix("x-")?;
    let ok = (1..=61).contains(&rest.len())
        && rest
            .bytes()
            .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-'));
    ok.then_some(share)
}

/// `true` when `id` is accepted by `lapis_domain::CanonicalId::parse`.
pub fn valid_canonical_id(id: &str) -> bool {
    if id.len() > 160 {
        return false;
    }
    let Some((namespace, key)) = id.split_once(':') else {
        return false;
    };
    let namespace = namespace.to_ascii_lowercase();
    let namespace_ok = !namespace.is_empty()
        && namespace
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    if !namespace_ok || key.is_empty() || key.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    match namespace.as_str() {
        "steam" | "gog" => key.bytes().all(|b| b.is_ascii_digit()),
        "lapis-tree-v1" => key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit()),
        _ => true,
    }
}

fn str_member<'a>(object: &'a Map<String, Value>, key: &str) -> Result<&'a str, String> {
    object
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("card needs a string {key}"))
}

fn positive(object: &Map<String, Value>, key: &str) -> Result<u64, String> {
    match object.get(key).and_then(Value::as_u64) {
        Some(n) if n > 0 => Ok(n),
        _ => Err(format!("card {key} must be above 0")),
    }
}

fn version_object(value: Option<&Value>) -> Option<Value> {
    let object = value?.as_object()?;
    let mut out = Map::new();
    for key in ["buildId", "branch", "label", "updatedAt"] {
        match object.get(key) {
            None | Some(Value::Null) => {}
            Some(Value::String(s)) => {
                out.insert(key.to_owned(), Value::String(s.clone()));
            }
            Some(_) => return None,
        }
    }
    Some(Value::Object(out))
}

fn game(object: &Map<String, Value>, share: &str) -> Result<GameCard, String> {
    let tree_hash = str_member(object, "treeHash")?;
    if !is_tree_hash(tree_hash) {
        return Err("treeHash is not a tree:blake3 hash".to_owned());
    }
    if game_share(tree_hash).as_deref() != Some(share) {
        return Err("share does not match treeHash".to_owned());
    }
    let canonical_id = str_member(object, "canonicalId")?;
    if !valid_canonical_id(canonical_id) {
        return Err("canonicalId is not valid".to_owned());
    }
    let title = str_member(object, "title")?;
    if !(1..=256).contains(&title.chars().count()) || has_control(title) {
        return Err("title must be 1 to 256 characters without control characters".to_owned());
    }
    let actions = match object.get("actions") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(items)) => validate_actions(items)?,
        Some(_) => return Err("actions must be an array".to_owned()),
    };
    Ok(GameCard {
        share: share.to_owned(),
        tree_hash: tree_hash.to_owned(),
        canonical_id: canonical_id.to_owned(),
        title: title.to_owned(),
        size_bytes: positive(object, "sizeBytes")?,
        file_count: positive(object, "fileCount")?,
        actions,
        version: version_object(object.get("version")),
    })
}

fn extension(
    object: &Map<String, Value>,
    share: &str,
    this_platform: &str,
) -> Result<ExtensionCard, String> {
    let id = str_member(object, "id")?;
    let version = str_member(object, "version")?;
    if id.is_empty() || version.is_empty() {
        return Err("id and version must not be empty".to_owned());
    }
    if str_member(object, "platform")? != this_platform {
        return Err("card is for another platform".to_owned());
    }
    let blake3 = str_member(object, "blake3")?;
    if !is_hex64(blake3) {
        return Err("blake3 is not 64 lowercase hex digits".to_owned());
    }
    if extension_share(id, version, blake3) != share {
        return Err("share does not match the extension".to_owned());
    }
    Ok(ExtensionCard {
        share: share.to_owned(),
        id: id.to_owned(),
        version: version.to_owned(),
        platform: this_platform.to_owned(),
        blake3: blake3.to_owned(),
        size_bytes: positive(object, "sizeBytes")?,
    })
}

/// Parses and validates a card. Any violation is an error (`p2p.bad-offer`).
pub fn parse_card(bytes: &[u8], file_name: &str, this_platform: &str) -> Result<Card, String> {
    if bytes.len() > OFFER_FILE_MAX {
        return Err("card is larger than 64 KiB".to_owned());
    }
    let file_share = offer_file_share(file_name).ok_or("not an offer card file name")?;
    let value: Value =
        serde_json::from_slice(bytes).map_err(|e| format!("card is not JSON: {e}"))?;
    let object = value.as_object().ok_or("card must be an object")?;
    if object.get("lapisOffer").and_then(Value::as_u64) != Some(1) {
        return Err("lapisOffer must be 1".to_owned());
    }
    if str_member(object, "share")? != file_share {
        return Err("share does not match the file name".to_owned());
    }
    match str_member(object, "kind")? {
        "game" => game(object, file_share).map(Card::Game),
        "extension" => extension(object, file_share, this_platform).map(Card::Extension),
        other => Err(format!("unknown card kind {other}")),
    }
}
