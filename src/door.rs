//! The door to a tool's frontend: one HTTP request, carried to the
//! tool that serves it.
//!
//! A tool's frontend is reached through the civilization, which asks this
//! tool's authorizer, starts the tool where it is stopped, and tells the tool who
//! asks. So a request the browser makes is made again here, as the
//! civilization's `frontend` request.
//!
//! The rules:
//!
//! 1. **A request is a head, then its body in pieces, then its end.**
//! 2. **The answer is a head, then its body in pieces**; or that the
//!    tool is not found, that the authorizer refused it, that its
//!    image declares no frontend, or an error. Nothing follows one of
//!    those.
//! 3. **An answer of status `101` switches the protocol**: after it,
//!    what is sent as body is what the page sends, and what comes as
//!    body is what the tool sends, until either side ends. That is a
//!    WebSocket, carried on the one request.
//! 4. **Letting go of a request ends it**, which is what lets the tool
//!    behind it stop.
//! 5. **By hand, a door is an address.** Where the environment names
//!    one for a tool, the request goes straight there, with no civilization:
//!    for a tool run beside this one to be tried, and for the tests.
//! 6. **What the arguments name is what may be opened**: every tool, or
//!    the [`Reach`] of a list. Whether one has a frontend is not in a
//!    list, and is found when it is opened.
//! 7. **A tool with tabs is held up.** A lazy tool is stopped when it
//!    is idle, and a tab on a page that keeps no connection open
//!    would let it be. So while there is a tab, a scope is kept open
//!    on the civilization connection, which the civilization counts as a
//!    hold: a [`Reach`]'s lists, or where every tool is reached, a list
//!    of nothing.
//! 8. **Every request says why it is made**, for the authorizer.

use std::collections::{BTreeSet, HashMap};
use std::convert::Infallible;
use std::pin::Pin;
use std::sync::Arc;

use bytes::Bytes;
use diverge_sdk::container_proxy::inside::Client;
use diverge_sdk::civilization::endpoints::{agents, tools};
use diverge_sdk::civilization::key::exact;
use diverge_sdk::shared::containers::frontend::request::Head;
use futures_util::{Stream, StreamExt as _};
use http_body_util::combinators::BoxBody;
use http_body_util::{BodyExt, Empty, StreamBody};
use hyper_util::rt::TokioIo;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::sync::mpsc;

use crate::arguments::Tools;
use crate::civilization::Civilization;
use crate::link::Tool;
use crate::reach::{Not, Reach, Said, Saying, Source, Whole};
use crate::state::Own;

/// What names, in the environment, the doors that are addresses: a
/// JSON object of a tool's link to the address its program serves at,
/// as `{"diverge://…/frontend": "127.0.0.1:8081"}`. Rule 5.
pub const BY_HAND: &str = "FRONTEND_BY_HAND";

/// Why each request is made: rule 8.
const OPENING: &str = "The agent that has this Frontend is using this tool's frontend, in its browser";
const LISTING: &str = "Listing the tools whose frontends the agent that has this Frontend may open, as its template names them";
const RECORD: &str = "Reading which tools are attached to an agent, whose tools' frontends this Frontend's template lets its agent open";
const TEMPLATE: &str = "Reading which tools an agent has by its template, whose tools' frontends this Frontend's template lets its agent open";
const HOLDING: &str = "Staying up while the agent that has this Frontend has tabs open: this lists nothing";

/// A request the authorizer refused: what it was for, and what was said
/// of it, if anything was.
fn unauthorized(what: &str, why: Option<String>) -> String {
    let why = why.map(|why| format!(": {why}")).unwrap_or_default();
    format!("this Frontend is not authorized to {what}{why}")
}

/// A request the authorizer gave no answer to, and why.
fn unanswered(what: &str, why: &str) -> String {
    format!("whether this Frontend may {what} could not be asked of its authorizer: {why}")
}

/// One piece of an answer: rules 2 and 3.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Frame {
    /// The head: first, and once.
    Head {
        /// The status code.
        status: u16,
        /// The headers, in their order.
        headers: Vec<(String, String)>,
    },
    /// A piece of the body, or after a `101`, of what the tool sends.
    Body(Bytes),
    /// Nothing is the tool named.
    NotFound,
    /// The authorizer refused it, and why.
    Refused(String),
    /// The tool's image declares no frontend.
    NoFrontend,
    /// No answer, or one broken off, and why.
    Error(String),
}

/// An answer, a piece at a time, to its end.
pub type Answers = Pin<Box<dyn Stream<Item = Frame> + Send>>;

/// What a door by hand is sent: rule 1.
pub enum Sent {
    /// A piece of the body.
    Body(Bytes),
    /// Its end.
    End,
}

/// The way into an open request: rules 1, 3 and 4.
pub enum Writer {
    /// A tool's, on the civilization.
    Civilization(tools::frontend::client::execute::Frontend),
    /// One by hand.
    Hand(mpsc::Sender<Sent>),
}

impl Writer {
    /// Send a piece of the body: resolved once it is taken, so that
    /// the pieces keep their order. Whether it was.
    pub async fn body(&self, bytes: &[u8]) -> bool {
        match self {
            Writer::Civilization(way) => way.body(bytes).await.is_ok(),
            Writer::Hand(way) => way.send(Sent::Body(Bytes::copy_from_slice(bytes))).await.is_ok(),
        }
    }

    /// End the body.
    pub async fn end(&self) {
        match self {
            Writer::Civilization(way) => drop(way.end().await),
            Writer::Hand(way) => drop(way.send(Sent::End).await),
        }
    }

    /// Let go of the request: rule 4.
    pub async fn cancel(&self) {
        match self {
            Writer::Civilization(way) => drop(way.cancel().await),
            // Letting go of the sender is what ends one by hand.
            Writer::Hand(_) => {}
        }
    }
}

/// The doors: the civilization, and where the environment names any, the
/// addresses that stand in for it.
#[derive(Default)]
pub struct Doors {
    /// The civilization, over one connection kept.
    pub civilization: Arc<Civilization>,
    /// The doors that are addresses, by the tool's link: rule 5.
    hand: HashMap<String, String>,
}

impl Doors {
    /// The doors the environment names: rule 5. With none named, or
    /// what is named unread, every door is the civilization's.
    pub fn of_environment() -> Doors {
        let hand = std::env::var(BY_HAND).ok().and_then(|named| serde_json::from_str(&named).ok()).unwrap_or_default();
        Doors { civilization: Arc::default(), hand }
    }

    /// Doors that are these addresses, and no civilization's.
    #[cfg(test)]
    pub fn by_hand(hand: &[(&Tool, &str)]) -> Doors {
        Doors { civilization: Arc::default(), hand: hand.iter().map(|(tool, address)| (tool.link(), (*address).to_string())).collect() }
    }

    /// Whether any door is an address: the tool is then run by hand.
    pub fn handed(&self) -> bool {
        !self.hand.is_empty()
    }

    /// Open a request on `tool`'s frontend: its answer, and the way
    /// into it. An error where it could not be asked at all.
    pub async fn open(&self, client: &Client, tool: &Tool, head: Head) -> Result<(Answers, Writer), String> {
        // Rule 5.
        if self.handed() {
            return match self.hand.get(&tool.link()) {
                Some(address) => hand(address, head).await,
                None => Ok((Box::pin(futures_util::stream::iter([Frame::NotFound])), Writer::Hand(mpsc::channel(1).0))),
            };
        }
        use tools::frontend::client::{execute, request};
        use tools::frontend::server::response;
        let request = request::Frame { tool: tool.reference(), head, justification: Some(OPENING.to_string()), relay: None };
        let (answers, way) = self
            .civilization
            .open(client, "the tool's frontend", |handle| {
                let request = request.clone();
                async move { execute::execute(&handle, &request).await }
            })
            .await?;
        let answers = answers.map(|answer| match answer {
            Ok(response::Frame::Head(head)) => Frame::Head { status: head.status, headers: head.headers },
            Ok(response::Frame::Body(bytes)) => Frame::Body(bytes),
            Ok(response::Frame::NotFound) => Frame::NotFound,
            Ok(response::Frame::Unauthorized) => Frame::Refused(unauthorized("open that tool's frontend", None)),
            Ok(response::Frame::UnauthorizedWithMessage(why)) => Frame::Refused(unauthorized("open that tool's frontend", Some(why))),
            Ok(response::Frame::UnauthorizedWithError(error)) => Frame::Error(unanswered("open that tool's frontend", &error.0.to_string())),
            Ok(response::Frame::NoFrontend) => Frame::NoFrontend,
            Ok(response::Frame::Error(error)) => Frame::Error(error.0.to_string()),
            Err(error) => Frame::Error(format!("the civilization's answer was lost: {error}")),
        });
        Ok((Box::pin(answers), Writer::Civilization(way)))
    }
}

/// A tool the civilization lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    /// The tool.
    pub tool: Tool,
    /// A name to know it by, where there is one: the name of the
    /// agent it is of.
    pub name: Option<String>,
    /// Where its image is published, where that is said.
    pub image: Option<String>,
    /// Whether its container runs now.
    pub deployed: bool,
}

/// What keeps this tool's container up while it has tabs: a scope
/// open on its civilization connection, which is let go by letting go of
/// this. Rule 7.
pub struct Hold(#[expect(dead_code, reason = "held for what letting go of it does")] Box<dyn std::any::Any + Send>);

/// The civilization, as a [`Reach`] asks it.
struct Asking {
    civilization: Arc<Civilization>,
    client: Arc<Client>,
}

/// A tool, as the civilization lists it.
fn found(found: tools::list::server::response::Listed) -> Listed {
    use diverge_sdk::civilization::key;
    let (agent, name) = match found.owner {
        key::Owner::Agent(agent) => (Some((agent.template, agent.index)), agent.name),
        key::Owner::Template => (None, None),
    };
    let image = found.template.image.references.first().map(|reference| reference.name.clone());
    Listed { tool: Tool { template: found.id, agent }, name, image, deployed: found.deployed }
}

impl Source for Asking {
    async fn tools(&self, filter: tools::list::client::request::Filter) -> Result<Saying<Listed>, Not> {
        use tools::list::client::{execute, request};
        use tools::list::server::response::Frame as Heard;
        let request = request::Frame { justification: Some(LISTING.to_string()), relay: None, filter, arguments: false, count: None };
        let (answers, cancel) = self.civilization.open(&self.client, "the list of tools", |handle| {
            let request = request.clone();
            async move { execute::execute(&handle, &request).await }
        }).await.map_err(Not::Failed)?;
        Ok(Box::pin(answers.map(move |heard| {
            // Kept for as long as the answers are.
            let _ = &cancel;
            match heard {
                Ok(Heard::Added(listed) | Heard::Changed(listed)) => Said::Is(found(listed)),
                Ok(Heard::Removed(listed)) => Said::Gone(found(listed)),
                Ok(Heard::Listed) => Said::Whole,
                Ok(Heard::Unauthorized) => Said::Refused(unauthorized("list those tools", None)),
                Ok(Heard::UnauthorizedWithMessage(why)) => Said::Refused(unauthorized("list those tools", Some(why))),
                Ok(Heard::UnauthorizedWithError(error)) => Said::Failed(unanswered("list those tools", &error.0.to_string())),
                Ok(Heard::Error(error)) => Said::Failed(format!("the civilization could not list the tools: {}", error.0)),
                Err(error) => Said::Failed(format!("the civilization's list of tools was lost: {error}")),
            }
        })))
    }

    async fn attached(&self, agent: exact::Agent) -> Result<Saying<BTreeSet<String>>, Not> {
        use agents::list::client::{execute, request};
        use agents::list::server::response::Frame as Heard;
        let filter = request::Filter { agents: vec![agent], ..request::Filter::default() };
        let request = request::Frame { justification: Some(RECORD.to_string()), relay: None, filter, count: None };
        let (answers, cancel) = self.civilization.open(&self.client, "an agent's record", |handle| {
            let request = request.clone();
            async move { execute::execute(&handle, &request).await }
        }).await.map_err(Not::Failed)?;
        Ok(Box::pin(answers.map(move |heard| {
            // Kept for as long as the answers are.
            let _ = &cancel;
            match heard {
                Ok(Heard::Added(agent) | Heard::Changed(agent)) => Said::Is(agent.tools.into_keys().collect()),
                Ok(Heard::Removed(_)) => Said::Gone(BTreeSet::new()),
                Ok(Heard::Listed) => Said::Whole,
                Ok(Heard::Unauthorized) => Said::Refused(unauthorized("read an agent's record", None)),
                Ok(Heard::UnauthorizedWithMessage(why)) => Said::Refused(unauthorized("read an agent's record", Some(why))),
                Ok(Heard::UnauthorizedWithError(error)) => Said::Failed(unanswered("read an agent's record", &error.0.to_string())),
                Ok(Heard::Error(error)) => Said::Failed(format!("the civilization could not read an agent's record: {}", error.0)),
                Err(error) => Said::Failed(format!("the civilization's answer on an agent was lost: {error}")),
            }
        })))
    }

    async fn template(&self, id: String) -> Result<BTreeSet<String>, Not> {
        use agents::templates::get::client::{execute, request};
        use agents::templates::get::server::response::Frame as Heard;
        let request = request::Frame { id, arguments: false, justification: Some(TEMPLATE.to_string()), relay: None };
        let heard = self.civilization.open(&self.client, "an agent template", |handle| {
            let request = request.clone();
            async move { execute::execute(&handle, &request).await }
        }).await.map_err(Not::Failed)?;
        // One answer, and not a stream of them.
        match heard {
            Heard::Found(listed) => Ok(listed.template.tools.into_iter().collect()),
            Heard::NotFound => Ok(BTreeSet::new()),
            Heard::Unauthorized => Err(Not::Refused(unauthorized("read an agent template", None))),
            Heard::UnauthorizedWithMessage(why) => Err(Not::Refused(unauthorized("read an agent template", Some(why)))),
            Heard::UnauthorizedWithError(error) => Err(Not::Failed(unanswered("read an agent template", &error.0.to_string()))),
            Heard::Error(error) => Err(Not::Failed(format!("the civilization could not read an agent template: {}", error.0))),
        }
    }
}

impl Doors {
    /// What a list in the arguments reaches, followed: rule 6. `None`
    /// where every tool is reached, or it is run by hand.
    pub fn reach(&self, client: &Arc<Client>, own: Option<&Own>) -> Result<Option<Reach>, String> {
        if self.handed() {
            return Ok(None);
        }
        let own = own.ok_or("this Frontend has not been registered yet")?;
        let Tools::Only(entries) = &own.tools else { return Ok(None) };
        let source = Arc::new(Asking { civilization: Arc::clone(&self.civilization), client: Arc::clone(client) });
        Ok(Some(Reach::followed(source, entries, &own.agent.clone().into())))
    }

    /// The tools whose frontends the agent may open, and why any are not
    /// known: rule 6. By hand, they are the doors named.
    pub async fn listed(&self, client: &Arc<Client>, own: Option<&Own>) -> Result<Whole, String> {
        if self.handed() {
            return Ok(Whole { tools: self.hand.keys().filter_map(|link| Tool::read(link).ok()).map(|tool| Listed { tool, name: None, image: None, deployed: true }).collect(), trouble: Vec::new() });
        }
        if let Some(reach) = self.reach(client, own)? {
            return Ok(reach.whole().await);
        }
        // Every tool: the one list of no filter.
        let source = Asking { civilization: Arc::clone(&self.civilization), client: Arc::clone(client) };
        let mut whole = Whole::default();
        let mut saying = match source.tools(tools::list::client::request::Filter::default()).await {
            Ok(saying) => saying,
            Err(Not::Refused(why) | Not::Failed(why)) => return Err(why),
        };
        loop {
            match saying.next().await {
                Some(Said::Is(listed)) => whole.tools.push(listed),
                Some(Said::Gone(listed)) => whole.tools.retain(|other| other.tool != listed.tool),
                Some(Said::Whole) => return Ok(whole),
                Some(Said::Refused(why) | Said::Failed(why)) => return Err(why),
                None => return Err("the civilization ended its list of tools before it was whole".to_string()),
            }
        }
    }

    /// Hold this tool's container up: rule 7. Nothing where it is run
    /// by hand, or where the civilization would not open the scope: a tab
    /// that keeps a connection open holds it all the same.
    pub async fn held(&self, client: &Client) -> Option<Hold> {
        if self.handed() {
            return None;
        }
        use tools::list::client::{execute, request};
        // A list of nothing, never finished: the least a scope can be.
        let request = request::Frame { count: Some(0), justification: Some(HOLDING.to_string()), ..request::Frame::default() };
        let opened = self
            .civilization
            .open(client, "the hold", |handle| {
                let request = request.clone();
                async move { execute::execute(&handle, &request).await }
            })
            .await
            .ok()?;
        Some(Hold(Box::new(opened)))
    }
}

/// Whether a head asks for the protocol to be switched: rule 3.
pub fn upgrades(headers: &[(String, String)]) -> bool {
    headers.iter().any(|(name, _)| name.eq_ignore_ascii_case("upgrade"))
}

/// A request made straight at `address`: rule 5. What a civilization would
/// carry is carried here by one HTTP connection.
async fn hand(address: &str, head: Head) -> Result<(Answers, Writer), String> {
    let stream = tokio::net::TcpStream::connect(address).await.map_err(|error| format!("nothing answers at {address}: {error}"))?;
    let (mut sender, connection) = hyper::client::conn::http1::handshake::<_, BoxBody<Bytes, Infallible>>(TokioIo::new(stream)).await.map_err(|error| error.to_string())?;
    tokio::spawn(connection.with_upgrades());
    let upgrade = upgrades(&head.headers);
    let (way, sent) = mpsc::channel::<Sent>(1);
    let (frames, answers) = mpsc::channel::<Frame>(8);
    let mut request = hyper::Request::builder().method(head.method.as_str()).uri(head.path.as_str()).header("host", address);
    for (name, value) in &head.headers {
        request = request.header(name.as_str(), value.as_str());
    }
    tokio::spawn(async move {
        // Rule 1: the body, where the request has one, is what is sent
        // until its end. A request that switches the protocol has none.
        let (body, mut sent): (BoxBody<Bytes, Infallible>, Option<mpsc::Receiver<Sent>>) = if upgrade {
            (BodyExt::boxed(Empty::new()), Some(sent))
        } else {
            let pieces = futures_util::stream::unfold(sent, |mut sent| async move {
                match sent.recv().await {
                    Some(Sent::Body(bytes)) => Some((Ok(hyper::body::Frame::data(bytes)), sent)),
                    Some(Sent::End) | None => None,
                }
            });
            (BodyExt::boxed(StreamBody::new(pieces)), None)
        };
        let Ok(request) = request.body(body) else {
            let _ = frames.send(Frame::Error("the request could not be made".to_string())).await;
            return;
        };
        let mut response = match sender.send_request(request).await {
            Ok(response) => response,
            Err(error) => {
                let _ = frames.send(Frame::Error(error.to_string())).await;
                return;
            }
        };
        let status = response.status().as_u16();
        let headers = response.headers().iter().filter_map(|(name, value)| value.to_str().ok().map(|value| (name.to_string(), value.to_string()))).collect();
        if frames.send(Frame::Head { status, headers }).await.is_err() {
            return;
        }
        // Rule 3.
        if let (101, Some(mut sent)) = (status, sent.take()) {
            let Ok(upgraded) = hyper::upgrade::on(&mut response).await else {
                let _ = frames.send(Frame::Error("the tool did not switch the protocol".to_string())).await;
                return;
            };
            let (mut from_tool, mut to_tool) = tokio::io::split(TokioIo::new(upgraded));
            let down = async {
                let mut buffer = vec![0u8; 64 * 1024];
                loop {
                    match from_tool.read(&mut buffer).await {
                        Ok(0) | Err(_) => break,
                        Ok(read) => {
                            if frames.send(Frame::Body(Bytes::copy_from_slice(&buffer[..read]))).await.is_err() {
                                break;
                            }
                        }
                    }
                }
            };
            let up = async {
                while let Some(Sent::Body(bytes)) = sent.recv().await {
                    if to_tool.write_all(&bytes).await.is_err() {
                        break;
                    }
                }
            };
            // Rule 4: either side's end is the end.
            tokio::select! {
                () = down => {}
                () = up => {}
            }
            return;
        }
        while let Some(piece) = response.body_mut().frame().await {
            match piece {
                Ok(piece) => {
                    if let Ok(bytes) = piece.into_data()
                        && frames.send(Frame::Body(bytes)).await.is_err()
                    {
                        return;
                    }
                }
                Err(error) => {
                    let _ = frames.send(Frame::Error(error.to_string())).await;
                    return;
                }
            }
        }
    });
    let answers = futures_util::stream::unfold(answers, |mut answers| async move { answers.recv().await.map(|frame| (frame, answers)) });
    Ok((Box::pin(answers), Writer::Hand(way)))
}
