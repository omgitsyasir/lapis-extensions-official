//! The only code that knows contract names beyond the wire literals.
//!
//! Everything lapis-core v0.1.0-beta.11 lacks lives here: limits, the transport rule, the topic
//! names, the data wrapper and the method names. When core publishes the real shapes, the
//! change is this module plus the literals in `src/wire.rs`, the manifests and the fixtures.

pub mod forget;
pub mod limits;
pub mod mapping;
pub mod names;
pub mod notify;
pub mod pair;
pub mod send;
pub mod topics;
pub mod transport;
pub mod wrapper;

pub use limits::{
    check_message_len, check_ttl, MAX_APP_DATA_BYTES, MAX_MESSAGE_BYTES, MAX_PAIRING_BYTES,
    MAX_TRANSPORTS_PER_SEND, MAX_TRANSPORT_IDS, MAX_TTL_SECONDS, WRAPPER_VERSION,
};
pub use mapping::TransportState;
pub use topics::{topic_for_scope, TOPIC_FRIENDS, TOPIC_OWN};
pub use transport::{TransportId, TRANSPORT_KIND};
