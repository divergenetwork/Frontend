//! What every door of the program shares.

use std::sync::{Arc, OnceLock};

use diverge_sdk::container_proxy::inside::Client;
use diverge_sdk::daemon::key;

use crate::door::Doors;
use crate::tabs::Tabs;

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
    /// The tabs, and the browser they are in.
    pub tabs: Tabs,
    /// What its registration gave it, once it is registered.
    pub own: OnceLock<Own>,
}

/// The state, shared.
pub type Shared = Arc<State>;
