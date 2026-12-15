use std::cell::RefCell;

use super::*;

/// Records every call and answers with a canned result.
pub(crate) struct Recorder {
    pub calls: RefCell<Vec<(String, Value)>>,
    pub answer: Value,
}

impl Recorder {
    pub fn new(answer: Value) -> Self {
        Self {
            calls: RefCell::new(Vec::new()),
            answer,
        }
    }

    pub fn last(&self) -> (String, Value) {
        self.calls.borrow().last().cloned().unwrap()
    }
}

impl Daemon for Recorder {
    fn call(&self, method: &str, params: Value) -> Result<Value, RpcError> {
        self.calls.borrow_mut().push((method.to_owned(), params));
        Ok(self.answer.clone())
    }
}

fn status() -> Value {
    json!({"deviceId":"DEV-A","name":null,"role":"full","state":"connected-lan",
        "autoAccept":true,"rttMillis":3})
}

#[test]
fn peers_calls_send_exact_params() {
    let r = Recorder::new(json!([status()]));
    let list = peers_list(&r).unwrap();
    assert_eq!(r.last(), ("v1.peers.list".into(), json!({})));
    assert_eq!(list[0].device_id, "DEV-A");
    assert_eq!(list[0].name, "");
    assert!(list[0].online());

    let r = Recorder::new(json!({"ok":true}));
    peers_remove(&r, "DEV-A").unwrap();
    assert_eq!(
        r.last(),
        ("v1.peers.remove".into(), json!({"deviceId":"DEV-A"}))
    );

    let r = Recorder::new(status());
    peer_role(&r, "DEV-A", Role::Full).unwrap();
    assert_eq!(
        r.last(),
        ("v1.peer.role".into(), json!({"peer":"DEV-A","role":"full"}))
    );
    peer_set_name(&r, "DEV-A", "Laptop").unwrap();
    assert_eq!(
        r.last(),
        (
            "v1.peer.set".into(),
            json!({"peer":"DEV-A","name":"Laptop"})
        )
    );
}

#[test]
fn config_paths_pass_verbatim() {
    let r = Recorder::new(json!({"ok":true}));
    config_get(&r, None).unwrap();
    assert_eq!(r.last(), ("v1.config.get".into(), json!({})));
    config_get(&r, Some("/extensions/dev.lapis.sync")).unwrap();
    assert_eq!(r.last().1, json!({"path":"/extensions/dev.lapis.sync"}));
    config_set(&r, "shares.-", &json!({"name":"x"})).unwrap();
    assert_eq!(
        r.last(),
        (
            "v1.config.set".into(),
            json!({"path":"shares.-","value":{"name":"x"}})
        )
    );
    config_unset(&r, "mesh.enabled").unwrap();
    assert_eq!(
        r.last(),
        ("v1.config.unset".into(), json!({"path":"mesh.enabled"}))
    );
}

#[test]
fn pairing_omits_absent_optionals() {
    let info = json!({"sessionId":"s1","mode":"invite","uri":"lapis://pair?x","expiresAt":"t"});
    let r = Recorder::new(info);
    let got = pair_start_invite(&r, None).unwrap();
    assert_eq!(got.session_id, "s1");
    assert_eq!(got.code, "");
    assert_eq!(r.last(), ("v1.pair.start".into(), json!({"mode":"invite"})));
    pair_start_invite(&r, Some(60)).unwrap();
    assert_eq!(r.last().1, json!({"mode":"invite","ttlSeconds":60}));

    let r = Recorder::new(status());
    pair_accept(&r, "lapis://pair?x", None).unwrap();
    assert_eq!(
        r.last(),
        ("v1.pair.accept".into(), json!({"code":"lapis://pair?x"}))
    );
    pair_accept(&r, "c", Some("Desk")).unwrap();
    assert_eq!(r.last().1, json!({"code":"c","name":"Desk"}));

    pair_cancel(&r, "s1").unwrap();
    assert_eq!(
        r.last(),
        ("v1.pair.cancel".into(), json!({"sessionId":"s1"}))
    );
}

#[test]
fn unreadable_answers_are_internal_errors() {
    let r = Recorder::new(json!("nope"));
    match peers_list(&r) {
        Err(RpcError::Rpc { code, message }) => {
            assert_eq!(code, -32603);
            assert!(message.starts_with("unreadable daemon answer"), "{message}");
        }
        other => panic!("{other:?}"),
    }
    let r = Recorder::new(json!({"peers":[status()]}));
    assert_eq!(peers_list(&r).unwrap().len(), 1);
}
