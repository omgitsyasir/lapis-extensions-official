use std::io::Write;
use std::sync::{Arc, Mutex};

use serde_json::Value;

use super::*;

struct SharedBuf(Arc<Mutex<Vec<u8>>>);

impl Write for SharedBuf {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if let Ok(mut inner) = self.0.lock() {
            inner.extend_from_slice(buf);
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn sample_line() -> &'static str {
    r#"{"jsonrpc":"2.0","id":1,"method":"acquire","params":{"protocolVersion":1,"capability":"acquisition:depot","jobId":"job-1","canonicalId":"steam:440","title":"Team Fortress 2","stagingDir":"C:\\stage","dataDir":"C:\\data","driverState":null,"attempt":2}}"#
}

#[test]
fn parses_a_plain_v1_acquire() {
    let request = parse_request(sample_line().as_bytes()).expect("valid request");
    assert_eq!(request.params.steam_app_id(), Ok(440));
    assert_eq!(request.params.attempt, 2);
    assert_eq!(
        request.params.staging_dir,
        std::path::PathBuf::from("C:\\stage")
    );
    assert!(request.params.selection.is_none());
    assert!(request.params.existing_install_dir.is_none());
}

#[test]
fn parses_additive_delta_and_selection_fields() {
    let line = r#"{"jsonrpc":"2.0","id":1,"method":"acquire","params":{"protocolVersion":2,"capability":"acquire","jobId":"j","canonicalId":"steam:440","title":"TF2","stagingDir":"C:\\s","dataDir":"C:\\d","driverState":"","attempt":1,"mode":"delta","existingInstallDir":"C:\\Lapis\\library\\TF2","installedVersion":{"buildId":"15","branch":"public","depots":[{"depotId":"441","manifestId":"88"},{"depotId":"442"}]},"selection":{"branch":"beta","os":"linux","osarch":"32","language":"french","includeDlc":false,"dlcIds":["4401"],"depotIds":["441","442"]}}}"#;
    let request = parse_request(line.as_bytes()).expect("valid request");
    let params = &request.params;
    assert_eq!(params.mode.as_deref(), Some("delta"));
    assert_eq!(
        params.existing_install_dir.as_deref(),
        Some(std::path::Path::new("C:\\Lapis\\library\\TF2"))
    );
    assert_eq!(params.installed_depots(), vec![(441, "88".to_owned())]);
    let selection = params.selection.as_ref().expect("selection");
    assert_eq!(selection.branch.as_deref(), Some("beta"));
    assert_eq!(selection.include_dlc, Some(false));
    assert_eq!(selection.depot_ids, vec!["441", "442"]);
}

#[test]
fn rejects_non_steam_ids_and_bad_lines() {
    let wrong = parse_request(
        br#"{"jsonrpc":"2.0","id":1,"method":"acquire","params":{"protocolVersion":1,"capability":"acquisition:depot","jobId":"j","canonicalId":"gog:1","stagingDir":"C:\\s"}}"#,
    )
    .expect_err("not steam");
    assert_eq!(wrong.error.code, "depot.unsupported-id");

    let bad_json = parse_request(b"{nope").expect_err("bad json");
    assert_eq!(bad_json.rpc_code, -32700);

    let unknown = parse_request(br#"{"jsonrpc":"2.0","id":1,"method":"version","params":{}}"#)
        .expect_err("unknown method");
    assert_eq!(unknown.rpc_code, -32601);

    let zero = parse_request(
        br#"{"jsonrpc":"2.0","id":1,"method":"acquire","params":{"protocolVersion":1,"capability":"acquisition:depot","jobId":"j","canonicalId":"steam:0","stagingDir":"C:\\s"}}"#,
    )
    .expect_err("zero");
    assert_eq!(zero.error.code, "depot.invalid-appid");
    assert_eq!(zero.rpc_code, -32602);
}

#[test]
fn wire_writes_one_json_object_per_line() {
    let buf = Arc::new(Mutex::new(Vec::new()));
    let wire = Wire::new(Box::new(SharedBuf(Arc::clone(&buf))));
    wire.log("hello");
    wire.progress(10, Some(100), Some(2.5));
    wire.driver_state("{\"done\":true}");
    wire.reply_result(
        &json!(1),
        &AcquireResultContent {
            version: Some(VersionPayload {
                build_id: Some("123".into()),
                branch: Some("public".into()),
                label: None,
                updated_at: None,
                depots: vec![DepotRef {
                    depot_id: "441".into(),
                    manifest_id: "88".into(),
                }],
            }),
            actions: Vec::new(),
        },
    );
    wire.reply_error(
        &Value::Null,
        -32602,
        &DepotError::new("depot.bad-params", "bad", false).with_action("fix it"),
    );

    let text = String::from_utf8(buf.lock().expect("lock").clone()).expect("utf8");
    let lines: Vec<Value> = text
        .lines()
        .map(|line| serde_json::from_str(line).expect("json line"))
        .collect();
    assert_eq!(lines.len(), 5);
    assert_eq!(lines[0]["method"], "log");
    assert_eq!(lines[0]["params"]["line"], "hello");
    assert_eq!(lines[1]["params"]["bytesDone"], 10);
    assert_eq!(lines[1]["params"]["bytesTotal"], 100);
    assert_eq!(lines[1]["params"]["bytesPerSecond"], 2.5);
    assert_eq!(lines[2]["params"]["state"], "{\"done\":true}");
    assert_eq!(
        lines[3]["result"]["content"]["version"]["depots"][0]["depotId"],
        "441"
    );
    assert!(lines[3]["result"]["content"]["actions"].is_null());
    assert_eq!(lines[4]["error"]["data"]["code"], "depot.bad-params");
    assert_eq!(lines[4]["error"]["data"]["action"], "fix it");
}
