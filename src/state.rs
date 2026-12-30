//! What every door of the program shares.

use std::sync::Arc;

use diverge_sdk::container_proxy::inside::Client;
use diverge_sdk::civilization::key;
use tokio::sync::OnceCell;

use crate::arguments::Tools;
use crate::door::Doors;
use crate::tabs::Tabs;
use crate::watch::Activity;

/// What a registration gave the tool, once and for all.
#[derive(Debug, Clone, PartialEq)]
pub struct Own {
    /// The agent this Frontend is of: the one whose tabs these are.
    pub agent: key::Agent,
    /// Its own tool template, by id: what, with the agent, a
    /// link to its own frontend names.
    pub template: String,
    /// The tools whose frontends the agent may open.
    pub tools: Tools,
}

/// The container's own: its client of the proxy beside it, and what
/// its registration gave it.
#[derive(Default)]
pub struct State {
    /// The proxy, as one client: the civilization.
    pub client: Arc<Client>,
    /// The doors to other tools' frontends.
    pub doors: Doors,
    /// The tabs, and the browser they are in.
    pub tabs: Tabs,
    /// What its registration gave it, once it is registered.
    pub own: OnceCell<Own>,
    /// What the agent did, for whoever watches: see
    /// [`watch`](crate::watch).
    pub activity: Activity,
}

/// The state, shared.
pub type Shared = Arc<State>;
