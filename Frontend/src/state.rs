//! What every door of the program shares.

use std::sync::{Arc, OnceLock};

use diverge_sdk::container_proxy::inside::Client;
use diverge_sdk::daemon::key;

use crate::door::Doors;

/// What a registration gave the tool, once and for all.
#[derive(Debug, Clone, PartialEq)]
pub struct Own {
    /// The agent this Frontend is of: the one whose tabs these are.
    pub agent: key::Agent,
}

/// The container's own: its client of the proxy beside it, and what
/// its registration gave it.
#[derive(Default)]
pub struct State {
    /// The proxy, as one client: the daemon.
    pub client: Client,
    /// The doors to other tools' frontends.
    pub doors: Doors,
    /// What its registration gave it, once it is registered.
    pub own: OnceLock<Own>,
}

impl State {
    /// What its registration gave it. Before its registration, none.
    #[expect(dead_code, reason = "no tool reads it yet")]
    pub fn own(&self) -> Result<&Own, String> {
        self.own.get().ok_or_else(|| "this Frontend is not registered yet".to_string())
    }
}

/// The state, shared.
pub type Shared = Arc<State>;
