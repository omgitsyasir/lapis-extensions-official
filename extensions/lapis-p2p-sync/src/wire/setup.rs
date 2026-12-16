//! Params of `initialize`, `configure`, `forget`, `test`, `status` and `x.members`. Members
//! this remote does not use (`kind`, `engineVersion`, `hostParams`, `config`, `secrets`, host
//! param members of `configure`) are accepted and dropped unread.

use serde::de::DeserializeOwned;
use serde::Deserialize;

use crate::backend::Request;
use crate::error::RpcError;

/// Parses params; the message never repeats a value.
pub(crate) fn params<T: DeserializeOwned>(p: &str) -> Result<T, RpcError> {
    serde_json::from_str(p).map_err(|e| {
        let what = match e.classify() {
            serde_json::error::Category::Data => "missing or mistyped member",
            _ => "not a JSON object",
        };
        RpcError::invalid_params(format!("invalid params: {what}"))
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Initialize {
    #[serde(default)]
    device_id: Option<String>,
    #[serde(default)]
    remote_ids: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Instance {
    remote_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Members {
    #[serde(default)]
    remote_id: Option<String>,
}

/// `None` when `method` is not one of these.
pub(crate) fn decode(method: &str, p: &str) -> Option<Result<Request, RpcError>> {
    let id = |p: &str| params::<Instance>(p).map(|i| i.remote_id);
    Some(match method {
        "initialize" => params::<Initialize>(p).map(|i| Request::Initialize {
            device_id: i.device_id,
            remote_ids: i.remote_ids,
        }),
        "configure" => id(p).map(|remote_id| Request::Configure { remote_id }),
        "forget" => id(p).map(|remote_id| Request::Forget { remote_id }),
        "test" => id(p).map(|remote_id| Request::Test { remote_id }),
        "status" => id(p).map(|remote_id| Request::Status { remote_id }),
        "x.members" => params::<Members>(p).map(|m| Request::Members {
            remote_id: m.remote_id,
        }),
        _ => return None,
    })
}
