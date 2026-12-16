use super::*;
use crate::description::{Description, Dlc};

fn line(method: &str, params: Value) -> Vec<u8> {
    let message = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    message.to_string().into_bytes()
}

fn base(extra: Value) -> Value {
    let mut params = json!({
        "protocolVersion": 1, "capability": "metadata:steam", "language": "en", "dataDir": "/d",
    });
    for (key, value) in extra.as_object().unwrap() {
        params[key] = value.clone();
    }
    params
}

fn rpc_code(result: Result<Request, Failure>) -> i64 {
    result.unwrap_err().rpc_code
}

#[test]
fn app_ids_are_plain_u32_digits() {
    assert_eq!(app_id("steam:105600"), Some(105_600));
    for bad in [
        "steam:",
        "steam:+5",
        "steam: 5",
        "steam:4294967296",
        "gog:1",
    ] {
        assert_eq!(app_id(bad), None, "{bad}");
    }
}

#[test]
fn tag_ids_are_plain_u32_digits() {
    assert_eq!(tag_id_of("1625"), Some(1625));
    for bad in [
        "",
        "abc",
        "1;2",
        "-1",
        "+1",
        " 1",
        "4294967296",
        "00000000000",
    ] {
        assert_eq!(tag_id_of(bad), None, "{bad}");
    }
}

#[test]
fn an_oversized_answer_becomes_an_error() {
    let description = Description {
        dlc: vec![Dlc {
            canonical_id: "steam:1".into(),
            name: "x".repeat(MAX_LINE),
            description: None,
            released_on: None,
            header: None,
        }],
        ..Description::default()
    };
    let line = response(Ok(description));
    let message: Value = serde_json::from_slice(&line).unwrap();
    assert_eq!(message["error"]["data"]["code"], "steam.bad-response");
}

#[test]
fn search_params_are_checked() {
    let search = |extra| parse(&line("search", base(extra)));
    let Ok(Request::Search(request)) = search(json!({"query": "  celeste ", "limit": 50})) else {
        panic!("a valid search");
    };
    assert_eq!((request.query.as_str(), request.limit), ("celeste", 50));
    let long = "é".repeat(201);
    for extra in [
        json!({"query": "", "limit": 5}),
        json!({"query": "   ", "limit": 5}),
        json!({"query": long, "limit": 5}),
        json!({"query": "a", "limit": 0}),
        json!({"query": "a", "limit": 51}),
        json!({"query": "a", "limit": -1}),
        json!({"query": "a", "limit": "5"}),
        json!({"query": "a"}),
        json!({"limit": 5}),
    ] {
        assert_eq!(rpc_code(search(extra.clone())), BAD_PARAMS, "{extra}");
    }
    let edge = json!({"query": "é".repeat(200), "limit": 1});
    assert!(search(edge).is_ok());
}

#[test]
fn discover_params_are_checked() {
    let discover = |extra| parse(&line("discover", base(extra)));
    let Ok(Request::Discover(tags)) = discover(json!({"mode": "tags"})) else {
        panic!("tags");
    };
    assert_eq!(tags.mode, Mode::Tags);
    let by_tag = discover(json!({"mode": "byTag", "tagId": "1625", "limit": 12}));
    let Ok(Request::Discover(by_tag)) = by_tag else {
        panic!("byTag");
    };
    assert_eq!(
        by_tag.mode,
        Mode::ByTag {
            tag_id: 1625,
            limit: 12
        }
    );
    for extra in [
        json!({"mode": "other"}),
        json!({}),
        json!({"mode": "byTag", "limit": 5}),
        json!({"mode": "byTag", "tagId": "1"}),
        json!({"mode": "byTag", "tagId": "abc", "limit": 5}),
        json!({"mode": "byTag", "tagId": "1;2", "limit": 5}),
        json!({"mode": "byTag", "tagId": 5, "limit": 5}),
        json!({"mode": "byTag", "tagId": "5", "limit": 51}),
        json!({"mode": "byTag", "tagId": "5", "limit": 0}),
    ] {
        assert_eq!(rpc_code(discover(extra.clone())), BAD_PARAMS, "{extra}");
    }
}

#[test]
fn the_method_and_the_common_params_are_checked() {
    let params = base(json!({"query": "a", "limit": 1}));
    assert_eq!(
        rpc_code(parse(&line("other", params.clone()))),
        UNKNOWN_METHOD
    );
    assert_eq!(
        rpc_code(parse(b"{\"jsonrpc\":\"2.0\",\"id\":1}")),
        UNKNOWN_METHOD
    );
    let wrong = [
        json!({"protocolVersion": 2}),
        json!({"capability": "metadata:gog"}),
    ];
    for extra in wrong {
        let mut p = params.clone();
        p[extra.as_object().unwrap().keys().next().unwrap()] =
            extra.as_object().unwrap().values().next().unwrap().clone();
        assert_eq!(rpc_code(parse(&line("search", p))), BAD_PARAMS);
    }
}

#[test]
fn presence_text_params_parse() {
    for external_id in ["440", "steam:440"] {
        let params = base(json!({"externalId": external_id, "language": "de-DE"}));
        let Ok(Request::PresenceText(request)) = parse(&line("presenceText", params)) else {
            panic!("a valid presenceText for {external_id}");
        };
        assert_eq!((request.app_id, request.language.as_str()), (440, "de-DE"));
    }
    let mut params = base(json!({"externalId": "440"}));
    params.as_object_mut().unwrap().remove("dataDir");
    assert_eq!(rpc_code(parse(&line("presenceText", params))), BAD_PARAMS);
}

#[test]
fn external_ids_accept_plain_and_prefixed_digits() {
    assert_eq!(external_app_id("440"), Some(440));
    assert_eq!(external_app_id("steam:440"), Some(440));
    assert_eq!(external_app_id("0"), Some(0));
    assert_eq!(external_app_id("4294967295"), Some(u32::MAX));
    for bad in [
        "",
        "steam:",
        "+440",
        " 440",
        "4294967296",
        "gog:1",
        "steam:44a",
        "steam:steam:1",
    ] {
        assert_eq!(external_app_id(bad), None, "{bad}");
    }
}

#[test]
fn methods_list_presence_text() {
    assert!(METHODS.contains(&"presenceText"));
    let params = base(json!({"externalId": "gog:1"}));
    let failure = parse(&line("presenceText", params)).unwrap_err();
    assert_eq!(failure.rpc_code, BAD_PARAMS);
    assert_eq!(failure.error, Some(Error::UnsupportedGame));
}

#[test]
fn presence_text_without_external_id_is_bad_request() {
    for params in [base(json!({})), base(json!({"externalId": 440}))] {
        let line = response::<()>(Err(parse(&line("presenceText", params)).unwrap_err()));
        let message: Value = serde_json::from_slice(&line).unwrap();
        assert_eq!(message["error"]["code"], BAD_PARAMS);
        assert_eq!(message["error"]["data"]["code"], "steam.bad-request");
    }
}

#[test]
fn response_within_caps_the_line() {
    let small = response_within(Ok(json!({"text": "x".repeat(100)})), 100);
    let message: Value = serde_json::from_slice(&small).unwrap();
    assert_eq!(message["error"]["data"]["code"], "steam.bad-response");
    let fits = response_within(Ok(json!({"text": "x"})), 100);
    let message: Value = serde_json::from_slice(&fits).unwrap();
    assert_eq!(message["result"]["text"], "x");
    assert!(fits.ends_with(b"\n"));
}
