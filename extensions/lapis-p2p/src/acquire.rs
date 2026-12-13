//! One `acquire` from request line to response (DESIGN section 7).

use std::io::{self, Write};
use std::path::Path;
use std::sync::mpsc::{Receiver, Sender};

use serde_json::{json, Value};

use crate::actions::validate_actions;
use crate::clock::{Clock, Timing};
use crate::daemon::{connect, read_info, Connector};
use crate::error::AcquireError;
use crate::finalize::finalize;
use crate::session::{Input, Session, Stop};
use crate::state::{self, DriverState, Phase, Problem};
use crate::wire::{parse_request, Out};

fn finish<W: Write>(
    out: &mut Out<W>,
    state: &mut DriverState,
    staging: &Path,
) -> Result<(String, Value), Stop> {
    let actions = validate_actions(&state.content.actions).map_err(AcquireError::bad_offer)?;
    state.phase = Phase::Finalize;
    out.driver_state(state)?;
    finalize(staging, &actions)?;
    state.phase = Phase::Done;
    out.driver_state(state)?;
    let mut content = json!({"actions": actions});
    if state.content.version.is_object() {
        content["version"] = state.content.version.clone();
    }
    Ok((state.tree_hash.clone(), content))
}

fn serve<W: Write>(
    request_line: &[u8],
    inputs: (Sender<Input>, Receiver<Input>),
    out: &mut Out<W>,
    connector: &dyn Connector,
    clock: &dyn Clock,
    timing: &Timing,
) -> Result<(String, Value), Stop> {
    let request = parse_request(request_line)?;
    let mut state = state::parse(request.driver_state.as_deref()).map_err(|p| match p {
        Problem::Missing(m) => AcquireError::no_offer(m),
        Problem::Bad(m) => AcquireError::bad_offer(m),
    })?;
    let staging = Path::new(&request.staging_dir);
    if state.phase != Phase::Pull {
        // The files are already here (or half moved): no daemon is needed.
        return finish(out, &mut state, staging);
    }
    let fallback = std::env::var("LAPIS_EXTENSION_DATA_DIR").ok();
    let info = read_info(&request.data_dir, fallback.as_deref())?;
    let (sender, receiver) = inputs;
    let client = connect(&info, connector, timing, sender)?;
    let mut session = Session::new(&client, out, &receiver, clock, timing, &mut state, staging);
    session.run()?;
    finish(out, &mut state, staging)
}

/// Serves one acquire. Returns an error only when stdout fails.
pub fn run(
    request_line: &[u8],
    inputs: (Sender<Input>, Receiver<Input>),
    out: &mut impl Write,
    connector: &dyn Connector,
    clock: &dyn Clock,
    timing: &Timing,
) -> io::Result<()> {
    let mut out = Out::new(out);
    match serve(request_line, inputs, &mut out, connector, clock, timing) {
        Ok((hash, content)) => out.result(&hash, content),
        Err(Stop::Failed(error)) => out.error(&error),
        Err(Stop::Io(error)) => Err(error),
    }
}
