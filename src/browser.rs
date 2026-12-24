//! The browser: one headless Chromium, and the one connection it is
//! told what to do over.
//!
//! The rules:
//!
//! 1. **It runs only while there are tabs.** It is started for the
//!    first, and ended with the last: a browser is most of what this
//!    tool holds in memory.
//! 2. **It has no display.** It is never looked at but through the
//!    tool, which asks it for what a page says and what a page shows.
//! 3. **It can reach nothing of its own accord.** It is started with a
//!    proxy that refuses everything, the loopback included, so that a
//!    page reaches only what its tab's own proxy lets it: see
//!    [`proxy`](crate::proxy).
//! 4. **Its profile is new each time**, and removed when it ends:
//!    nothing a page keeps outlives the browser.
//! 5. **It is told over its control port**, on the loopback, with one
//!    connection for every tab: each thing asked has a number, and its
//!    answer comes back under it, whatever else the browser says
//!    meanwhile.
//! 6. **What the browser says unasked is an event**, of one tab or of
//!    none, and whoever listens hears every one.
//! 7. **A browser that ends takes its tabs with it.** What is asked of
//!    it after is an error that says so.

use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use futures_util::{SinkExt as _, StreamExt as _};
use serde_json::{Value, json};
use tokio::process::{Child, Command};
use tokio::sync::{broadcast, mpsc, oneshot, watch};
use tokio_tungstenite::tungstenite::Message;

/// What names, in the environment, the browser's program, where it is
/// not the image's.
pub const PROGRAM: &str = "FRONTEND_BROWSER";

/// The browser's program in the image: Alpine's Chromium itself, and
/// not its launcher.
const CHROMIUM: &str = "/usr/lib/chromium/chromium";

/// How long the browser is given to answer one thing asked of it. A
/// browser that takes longer has hung, and the call that waits on it
/// is not left to wait for ever.
const ANSWER: Duration = Duration::from_secs(60);

/// What the browser said unasked: rule 6.
#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    /// The tab's session it is of, where it is one tab's.
    pub session: Option<String>,
    /// What happened, as the browser names it.
    pub method: String,
    /// What it says of it.
    pub params: Value,
}

/// One thing to ask: its number, its text, and where its answer goes.
type Asked = (u64, String, oneshot::Sender<Result<Value, String>>);

/// The connection the browser is told over: rule 5.
pub struct Control {
    ask: mpsc::Sender<Asked>,
    next: AtomicU64,
    events: broadcast::Sender<Event>,
    /// Whether the connection has ended: rule 7.
    ended: watch::Receiver<bool>,
}

impl Control {
    /// Connect to the browser at `address`, and keep the connection.
    async fn connected(address: &str) -> Result<Control, String> {
        let (socket, _) = tokio_tungstenite::connect_async(address).await.map_err(|error| format!("the browser's control port could not be reached: {error}"))?;
        let (mut to_browser, mut from_browser) = socket.split();
        let (ask, mut asked) = mpsc::channel::<Asked>(64);
        let (events, _) = broadcast::channel(1024);
        let (end, ended) = watch::channel(false);
        let said = events.clone();
        tokio::spawn(async move {
            let mut waiting: HashMap<u64, oneshot::Sender<Result<Value, String>>> = HashMap::new();
            loop {
                tokio::select! {
                    asked = asked.recv() => {
                        let Some((id, text, answer)) = asked else { break };
                        waiting.insert(id, answer);
                        if to_browser.send(Message::text(text)).await.is_err() {
                            break;
                        }
                    }
                    said_now = from_browser.next() => {
                        let Some(Ok(message)) = said_now else { break };
                        let Message::Text(text) = message else { continue };
                        let Ok(heard) = serde_json::from_str::<Value>(text.as_str()) else { continue };
                        match heard.get("id").and_then(Value::as_u64) {
                            // Rule 5.
                            Some(id) => {
                                if let Some(answer) = waiting.remove(&id) {
                                    let _ = answer.send(match heard.get("error") {
                                        Some(error) => Err(error.get("message").and_then(Value::as_str).map_or_else(|| error.to_string(), str::to_string)),
                                        None => Ok(heard.get("result").cloned().unwrap_or(Value::Null)),
                                    });
                                }
                            }
                            // Rule 6.
                            None => {
                                let _ = said.send(Event {
                                    session: heard.get("sessionId").and_then(Value::as_str).map(str::to_string),
                                    method: heard.get("method").and_then(Value::as_str).unwrap_or_default().to_string(),
                                    params: heard.get("params").cloned().unwrap_or(Value::Null),
                                });
                            }
                        }
                    }
                }
            }
            // Rule 7: whoever waits is told, and nobody waits again.
            for (_, answer) in waiting.drain() {
                let _ = answer.send(Err("the browser ended".to_string()));
            }
            end.send_replace(true);
        });
        Ok(Control { ask, next: AtomicU64::new(1), events, ended })
    }

    /// Ask the browser one thing, of a tab's `session` or of itself,
    /// and wait for its answer: rule 5.
    pub async fn told(&self, session: Option<&str>, method: &str, params: Value) -> Result<Value, String> {
        let id = self.next.fetch_add(1, Ordering::SeqCst);
        let mut asked = json!({ "id": id, "method": method, "params": params });
        if let Some(session) = session {
            asked["sessionId"] = json!(session);
        }
        let (answer, answered) = oneshot::channel();
        if self.ask.send((id, asked.to_string(), answer)).await.is_err() {
            return Err("the browser has ended, and its tabs with it".to_string());
        }
        match tokio::time::timeout(ANSWER, answered).await {
            Ok(Ok(answered)) => answered.map_err(|why| format!("the browser would not do `{method}`: {why}")),
            Ok(Err(_)) => Err("the browser has ended, and its tabs with it".to_string()),
            Err(_) => Err(format!("the browser did not answer `{method}` in {} seconds", ANSWER.as_secs())),
        }
    }

    /// What the browser says unasked from now on: rule 6.
    pub fn events(&self) -> broadcast::Receiver<Event> {
        self.events.subscribe()
    }

    /// Whether the connection has ended: rule 7.
    pub fn ended(&self) -> bool {
        *self.ended.borrow()
    }
}

/// What refuses everything: where the browser sends what no tab's
/// proxy is asked for. Rule 3.
struct Refuser {
    port: u16,
    task: tokio::task::JoinHandle<()>,
}

impl Refuser {
    async fn started() -> Result<Refuser, String> {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.map_err(|error| error.to_string())?;
        let port = listener.local_addr().map_err(|error| error.to_string())?.port();
        // A connection is taken, and let go at once.
        let task = tokio::spawn(async move {
            loop {
                let _ = listener.accept().await;
            }
        });
        Ok(Refuser { port, task })
    }
}

impl Drop for Refuser {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// What the browser is started with. Each of these either is needed
/// in a container, keeps the browser from reaching out by itself, or
/// lowers the memory it holds. Site isolation is left on.
pub fn started_with(profile: &str, refuser: u16) -> Vec<String> {
    let mut arguments: Vec<String> = [
        // Rule 2.
        "--headless=new",
        // A browser run as root, in a container that is its sandbox.
        "--no-sandbox",
        // The container's shared memory is small.
        "--disable-dev-shm-usage",
        "--password-store=basic",
        "--no-first-run",
        "--no-default-browser-check",
        // No process for a GPU there is none of.
        "--disable-gpu",
        // Nothing fetched or kept that no page asked for.
        "--disable-background-networking",
        "--disable-component-update",
        "--disable-sync",
        "--disable-default-apps",
        "--disable-extensions",
        // Nor the browser's own, which it would run a process of for
        // every tab.
        "--disable-component-extensions-with-background-pages",
        // No renderer kept warm, no page kept for Back, no process of
        // its own for sound, and none for an address bar there is none
        // of.
        "--disable-features=SpareRendererForSitePerProcess,BackForwardCache,Translate,MediaRouter,AudioServiceOutOfProcess,WebUIOmniboxPopup",
        "--disk-cache-size=33554432",
        "--window-size=1280,800",
        // Rule 3: nothing bypasses the proxy, the loopback included.
        "--proxy-bypass-list=<-loopback>",
        // Rule 5: a port of the system's choosing, on the loopback.
        "--remote-debugging-address=127.0.0.1",
        "--remote-debugging-port=0",
    ]
    .iter()
    .map(ToString::to_string)
    .collect();
    arguments.push(format!("--proxy-server=http://127.0.0.1:{refuser}"));
    arguments.push(format!("--user-data-dir={profile}"));
    arguments.push("about:blank".to_string());
    arguments
}

/// How many browsers this program has started: what tells one's
/// profile from the last one's.
static STARTED: AtomicU64 = AtomicU64::new(0);

/// A browser, running: rule 1.
pub struct Browser {
    child: Child,
    /// The connection it is told over.
    pub control: Arc<Control>,
    /// Its profile, which is its own: rule 4.
    pub profile: PathBuf,
    _refuser: Refuser,
}

impl Browser {
    /// Start a browser, and connect to it.
    pub async fn started() -> Result<Browser, String> {
        let program = std::env::var(PROGRAM).unwrap_or_else(|_| CHROMIUM.to_string());
        // Rule 4.
        let profile = std::env::temp_dir().join(format!("frontend-browser-{}-{}", std::process::id(), STARTED.fetch_add(1, Ordering::SeqCst)));
        let _ = tokio::fs::remove_dir_all(&profile).await;
        tokio::fs::create_dir_all(&profile).await.map_err(|error| format!("the browser's profile could not be made: {error}"))?;
        let refuser = Refuser::started().await?;
        let mut child = Command::new(&program)
            .args(started_with(&profile.to_string_lossy(), refuser.port))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|error| format!("the browser, `{program}`, could not be started: {error}"))?;
        // Rule 5: it writes where its control port is, once it listens.
        let port = profile.join("DevToolsActivePort");
        let mut address = None;
        for _ in 0..300 {
            if let Ok(written) = tokio::fs::read_to_string(&port).await {
                let mut lines = written.lines();
                if let (Some(port), Some(path)) = (lines.next(), lines.next())
                    && port.parse::<u16>().is_ok()
                {
                    address = Some(format!("ws://127.0.0.1:{port}{path}"));
                    break;
                }
            }
            if let Ok(Some(status)) = child.try_wait() {
                return Err(format!("the browser ended as it started: {status}"));
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let Some(address) = address else {
            let _ = child.kill().await;
            return Err("the browser did not open its control port".to_string());
        };
        let control = Arc::new(Control::connected(&address).await?);
        Ok(Browser { child, control, profile, _refuser: refuser })
    }

    /// End the browser, and remove its profile: rules 1 and 4.
    pub async fn ended(mut self) {
        let _ = self.control.told(None, "Browser.close", json!({})).await;
        if tokio::time::timeout(Duration::from_secs(10), self.child.wait()).await.is_err() {
            let _ = self.child.kill().await;
        }
        let _ = tokio::fs::remove_dir_all(&self.profile).await;
    }
}

/// The browser's program for a test, where the environment names one:
/// without it, a test of the browser tests nothing.
#[cfg(test)]
pub fn for_tests() -> bool {
    std::env::var(PROGRAM).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_browser_is_started_reaching_nothing_by_itself() {
        let arguments = started_with("/tmp/profile", 4242);
        // Rule 3: its proxy refuses everything, and nothing bypasses it.
        assert!(arguments.contains(&"--proxy-server=http://127.0.0.1:4242".to_string()) && arguments.contains(&"--proxy-bypass-list=<-loopback>".to_string()));
        // Rules 2, 4 and 5.
        assert!(arguments.contains(&"--headless=new".to_string()) && arguments.contains(&"--user-data-dir=/tmp/profile".to_string()) && arguments.contains(&"--remote-debugging-port=0".to_string()));
        // Site isolation is left on, and nothing makes it less of a browser.
        assert!(!arguments.iter().any(|argument| argument.contains("site-per-process") || argument.contains("IsolateOrigins") || argument.contains("disable-web-security")));
        assert_eq!(arguments.last().map(String::as_str), Some("about:blank"));
    }

    #[tokio::test]
    async fn a_browser_is_started_told_and_ended() {
        if !for_tests() {
            return;
        }
        let browser = Browser::started().await.expect("a browser");
        // Rule 5: asked, and answered.
        let version = browser.control.told(None, "Browser.getVersion", json!({})).await.expect("its version");
        assert!(version["product"].as_str().is_some_and(|product| product.contains("Chrom")), "{version}");
        // What it will not do is said, by the name of what was asked.
        assert!(browser.control.told(None, "No.suchThing", json!({})).await.expect_err("refused").contains("would not do `No.suchThing`"));
        let profile = browser.profile.clone();
        assert!(profile.exists() && !browser.control.ended());
        // Rules 1 and 4.
        browser.ended().await;
        assert!(!profile.exists());
    }
}
