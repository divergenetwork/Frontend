//! The door to a tool's frontend: one HTTP request, carried to the
//! tool that serves it.
//!
//! A tool's frontend is reached through the daemon, which judges the
//! grant, starts the tool where it is stopped, and tells the tool who
//! asks. So a request the browser makes is made again here, as the
//! daemon's `frontend` request.
//!
//! The rules:
//!
//! 1. **A request is a head, then its body in pieces, then its end.**
//! 2. **The answer is a head, then its body in pieces**; or that the
//!    tool is not found, that this tool may not open it, that its
//!    image declares no frontend, or an error. Nothing follows one of
//!    those.
//! 3. **An answer of status `101` switches the protocol**: after it,
//!    what is sent as body is what the page sends, and what comes as
//!    body is what the tool sends, until either side ends. That is a
//!    WebSocket, carried on the one request.
//! 4. **Letting go of a request ends it**, which is what lets the tool
//!    behind it stop.
//! 5. **By hand, a door is an address.** Where the environment names
//!    one for a tool, the request goes straight there, with no daemon:
//!    for a tool run beside this one to be tried, and for the tests.
//! 6. **The daemon lists the tools this one may open**: those its
//!    grants reach, of both kinds. Whether one has a frontend is not
//!    in a list, and is found when it is opened.
//! 7. **A tool with tabs is held up.** A lazy tool is stopped when it
//!    is idle, and a tab on a page that keeps no connection open
//!    would let it be. So while there is a tab, one scope is kept open
//!    on the daemon connection, which the daemon counts as a hold.

use std::collections::HashMap;
use std::convert::Infallible;
use std::pin::Pin;

use bytes::Bytes;
use diverge_sdk::container_proxy::inside::Client;
use diverge_sdk::daemon::endpoints::{dependency_tools, standalone_tools};
use diverge_sdk::shared::containers::frontend::request::Head;
use futures_util::{Stream, StreamExt as _};
use http_body_util::combinators::BoxBody;
use http_body_util::{BodyExt, Empty, StreamBody};
use hyper_util::rt::TokioIo;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::sync::mpsc;

use crate::daemon::Daemon;
use crate::link::Tool;

/// What names, in the environment, the doors that are addresses: a
/// JSON object of a tool's link to the address its program serves at,
/// as `{"diverge://…/frontend": "127.0.0.1:8081"}`. Rule 5.
pub const BY_HAND: &str = "FRONTEND_BY_HAND";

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
    /// This tool holds no grant that reaches it.
    Forbidden,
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
    /// A dependency tool's, on the daemon.
    Dependency(dependency_tools::frontend::client::execute::Frontend),
    /// A standalone tool's, on the daemon.
    Standalone(standalone_tools::frontend::client::execute::Frontend),
    /// One by hand.
    Hand(mpsc::Sender<Sent>),
}

impl Writer {
    /// Send a piece of the body: resolved once it is taken, so that
    /// the pieces keep their order. Whether it was.
    pub async fn body(&self, bytes: &[u8]) -> bool {
        match self {
            Writer::Dependency(way) => way.body(bytes).await.is_ok(),
            Writer::Standalone(way) => way.body(bytes).await.is_ok(),
            Writer::Hand(way) => way.send(Sent::Body(Bytes::copy_from_slice(bytes))).await.is_ok(),
        }
    }

    /// End the body.
    pub async fn end(&self) {
        match self {
            Writer::Dependency(way) => drop(way.end().await),
            Writer::Standalone(way) => drop(way.end().await),
            Writer::Hand(way) => drop(way.send(Sent::End).await),
        }
    }

    /// Let go of the request: rule 4.
    pub async fn cancel(&self) {
        match self {
            Writer::Dependency(way) => drop(way.cancel().await),
            Writer::Standalone(way) => drop(way.cancel().await),
            // Letting go of the sender is what ends one by hand.
            Writer::Hand(_) => {}
        }
    }
}

/// The doors: the daemon, and where the environment names any, the
/// addresses that stand in for it.
#[derive(Default)]
pub struct Doors {
    /// The daemon, over one connection kept.
    pub daemon: Daemon,
    /// The doors that are addresses, by the tool's link: rule 5.
    hand: HashMap<String, String>,
}

impl Doors {
    /// The doors the environment names: rule 5. With none named, or
    /// what is named unread, every door is the daemon's.
    pub fn of_environment() -> Doors {
        let hand = std::env::var(BY_HAND).ok().and_then(|named| serde_json::from_str(&named).ok()).unwrap_or_default();
        Doors { daemon: Daemon::default(), hand }
    }

    /// Doors that are these addresses, and no daemon's.
    #[cfg(test)]
    pub fn by_hand(hand: &[(&Tool, &str)]) -> Doors {
        Doors { daemon: Daemon::default(), hand: hand.iter().map(|(tool, address)| (tool.link(), (*address).to_string())).collect() }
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
        if let Some(dependency) = tool.dependency() {
            use dependency_tools::frontend::client::{execute, request};
            use dependency_tools::frontend::server::response;
            let request = request::Frame { dependency, head, relay: None };
            let (answers, way) = self
                .daemon
                .open(client, "the tool's frontend", |handle| {
                    let request = request.clone();
                    async move { execute::execute(&handle, &request).await }
                })
                .await?;
            let answers = answers.map(|answer| match answer {
                Ok(response::Frame::Head(head)) => Frame::Head { status: head.status, headers: head.headers },
                Ok(response::Frame::Body(bytes)) => Frame::Body(bytes),
                Ok(response::Frame::NotFound) => Frame::NotFound,
                Ok(response::Frame::Forbidden) => Frame::Forbidden,
                Ok(response::Frame::NoFrontend) => Frame::NoFrontend,
                Ok(response::Frame::Error(error)) => Frame::Error(error.0.to_string()),
                Err(error) => Frame::Error(format!("the daemon's answer was lost: {error}")),
            });
            return Ok((Box::pin(answers), Writer::Dependency(way)));
        }
        let Some(tool) = tool.standalone() else { return Err("the tool is of no kind that has a frontend".to_string()) };
        use standalone_tools::frontend::client::{execute, request};
        use standalone_tools::frontend::server::response;
        let request = request::Frame { tool, head, relay: None };
        let (answers, way) = self
            .daemon
            .open(client, "the tool's frontend", |handle| {
                let request = request.clone();
                async move { execute::execute(&handle, &request).await }
            })
            .await?;
        let answers = answers.map(|answer| match answer {
            Ok(response::Frame::Head(head)) => Frame::Head { status: head.status, headers: head.headers },
            Ok(response::Frame::Body(bytes)) => Frame::Body(bytes),
            Ok(response::Frame::NotFound) => Frame::NotFound,
            Ok(response::Frame::Forbidden) => Frame::Forbidden,
            Ok(response::Frame::NoFrontend) => Frame::NoFrontend,
            Ok(response::Frame::Error(error)) => Frame::Error(error.0.to_string()),
            Err(error) => Frame::Error(format!("the daemon's answer was lost: {error}")),
        });
        Ok((Box::pin(answers), Writer::Standalone(way)))
    }
}

/// A tool the daemon lists to this one: rule 6.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    /// The tool.
    pub tool: Tool,
    /// A name to know it by, where there is one: a standalone tool's
    /// own, or the name of the agent a dependency tool is of.
    pub name: Option<String>,
    /// Where its image is published, where that is said.
    pub image: Option<String>,
    /// Whether its container runs now.
    pub deployed: bool,
}

/// What keeps this tool's container up while it has tabs: a scope
/// open on its daemon connection, which is let go by letting go of
/// this. Rule 7.
pub struct Hold(#[expect(dead_code, reason = "held for what letting go of it does")] Box<dyn std::any::Any + Send>);

impl Doors {
    /// The tools whose frontends this tool may open, as the daemon
    /// lists them to it: rule 6. By hand, they are the doors named.
    pub async fn listed(&self, client: &Client) -> Result<Vec<Listed>, String> {
        if self.handed() {
            return Ok(self.hand.keys().filter_map(|link| Tool::read(link).ok()).map(|tool| Listed { tool, name: None, image: None, deployed: true }).collect());
        }
        let mut listed = Vec::new();
        {
            use dependency_tools::list::client::{execute, request};
            use dependency_tools::list::server::response::Frame as Said;
            use diverge_sdk::daemon::key;
            let request = request::Frame::default();
            let (mut answers, _cancel) = self
                .daemon
                .open(client, "the list of dependency tools", |handle| {
                    let request = request.clone();
                    async move { execute::execute(&handle, &request).await }
                })
                .await?;
            loop {
                match answers.next().await {
                    Some(Ok(Said::Added(found))) => {
                        let (agent, name) = match found.owner {
                            key::Owner::Agent(agent) => (Some((agent.template, agent.index)), agent.name),
                            key::Owner::Template => (None, None),
                        };
                        listed.push(Listed { tool: Tool::Dependency { template: found.id, agent }, name, image: found.template.image.references.first().map(|reference| reference.name.clone()), deployed: found.deployed });
                    }
                    Some(Ok(Said::Listed | Said::Forbidden)) => break,
                    Some(Ok(Said::Error(error))) => return Err(format!("the daemon could not list the dependency tools: {}", error.0)),
                    Some(Ok(_)) => {}
                    Some(Err(error)) => return Err(format!("the daemon did not finish listing the dependency tools: {error}")),
                    None => return Err("the daemon ended its list of dependency tools before it was whole".to_string()),
                }
            }
        }
        {
            use standalone_tools::list::client::{execute, request};
            use standalone_tools::list::server::response::Frame as Said;
            let request = request::Frame::default();
            let (mut answers, _cancel) = self
                .daemon
                .open(client, "the list of standalone tools", |handle| {
                    let request = request.clone();
                    async move { execute::execute(&handle, &request).await }
                })
                .await?;
            loop {
                match answers.next().await {
                    Some(Ok(Said::Added(found))) => listed.push(Listed { tool: Tool::Standalone { template: found.template, index: found.index }, name: found.name, image: None, deployed: found.deployed }),
                    Some(Ok(Said::Listed | Said::Forbidden)) => break,
                    Some(Ok(Said::Error(error))) => return Err(format!("the daemon could not list the standalone tools: {}", error.0)),
                    Some(Ok(_)) => {}
                    Some(Err(error)) => return Err(format!("the daemon did not finish listing the standalone tools: {error}")),
                    None => return Err("the daemon ended its list of standalone tools before it was whole".to_string()),
                }
            }
        }
        Ok(listed)
    }

    /// Hold this tool's container up: rule 7. Nothing where it is run
    /// by hand, or where the daemon would not open the scope: a tab
    /// that keeps a connection open holds it all the same.
    pub async fn held(&self, client: &Client) -> Option<Hold> {
        if self.handed() {
            return None;
        }
        use standalone_tools::list::client::{execute, request};
        // A list of nothing, never finished: the least a scope can be.
        let request = request::Frame { count: Some(0), ..request::Frame::default() };
        let opened = self
            .daemon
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

/// A request made straight at `address`: rule 5. What a daemon would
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
