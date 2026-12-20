//! The Discord IPC client: framing, endpoint discovery, the command client and the
//! reconnecting supervisor.

pub mod client;
pub mod endpoint;
pub mod frame;
pub mod supervisor;

pub use client::IpcClient;
pub use endpoint::{detect_local_discord, BoxedStream, IpcStream};
pub use frame::{Frame, Opcode};
pub use supervisor::{Backoff, Connector, Issue, LinkState, RealConnector, Supervisor};
