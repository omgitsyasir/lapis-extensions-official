//! The client side of the lapis-p2p daemon's control API (NDJSON JSON-RPC).

pub mod conn;
pub mod info;
pub mod rpc;
pub mod types;

pub use conn::{Conn, Connector, SystemConnector};
pub use info::{read_info, DaemonInfo};
pub use rpc::{connect, Daemon, DaemonClient, RpcError};
pub use types::{Event, TransferStatus};
