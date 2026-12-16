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
