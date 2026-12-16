//! The rich presence text tables of an app, keyless: `GetAppRichPresenceLocalization`.
//! Steam answers the asked language's list and the English one; an app without rich
//! presence has no `token_lists`.

use serde::Deserialize;
use serde_json::Value;

use super::{encode, nullable, API};
use crate::error::Error;
use crate::http::Client;

pub(crate) const PATH: &str = "/ICommunityService/GetAppRichPresenceLocalization/v1/";

#[derive(Debug, Deserialize)]
struct Response {
    #[serde(default, deserialize_with = "nullable")]
    token_lists: Vec<TokenList>,
}

#[derive(Debug, Deserialize)]
struct TokenList {
    #[serde(default)]
    language: Value,
    #[serde(default, deserialize_with = "nullable")]
    tokens: Vec<RawToken>,
}

#[derive(Debug, Deserialize)]
struct RawToken {
    #[serde(default)]
    name: Value,
    #[serde(default)]
    value: Value,
}

/// One language's table, in Steam's order.
#[derive(Debug, Default)]
pub(crate) struct Table {
    /// Steam's language name, as answered.
    pub language: String,
    pub tokens: Vec<(String, String)>,
    /// The tokens left out because their name or value was not a string.
    pub unusable: usize,
}

/// The address; it never holds a key.
pub(crate) fn url(app_id: u32, steam_language: &str) -> String {
    format!(
        "{API}{PATH}?appid={app_id}&language={}",
        encode(steam_language)
    )
}

/// The tables Steam answers for `app_id` in `steam_language` (a Steam language name).
pub(crate) fn fetch(
    client: &Client<'_>,
    app_id: u32,
    steam_language: &str,
) -> Result<Vec<Table>, Error> {
    let mut answer: Value = client.get_json(&url(app_id, steam_language))?;
    // An object only: serde would also read a struct from a list.
    let response = answer.get_mut("response").map(Value::take);
    let Some(response) = response.filter(Value::is_object) else {
        return Err(Error::BadResponse("Steam's answer was not understood"));
    };
    let response = Response::deserialize(response)
        .map_err(|_| Error::BadResponse("Steam's answer was not understood"))?;
    Ok(response.token_lists.into_iter().filter_map(table).collect())
}

fn table(list: TokenList) -> Option<Table> {
    let Value::String(language) = list.language else {
        return None;
    };
    let mut table = Table {
        language,
        ..Table::default()
    };
    for token in list.tokens {
        match (token.name, token.value) {
            (Value::String(name), Value::String(value)) => table.tokens.push((name, value)),
            _ => table.unusable += 1,
        }
    }
    Some(table)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_is_keyless_and_encodes_the_language() {
        let url = url(440, "s chinese&x=1");
        assert_eq!(
            url,
            "https://api.steampowered.com/ICommunityService/GetAppRichPresenceLocalization/v1/\
             ?appid=440&language=s%20chinese%26x%3D1"
        );
        assert!(!url.contains("key"));
        assert!(super::url(10, "german").ends_with("?appid=10&language=german"));
    }
}
