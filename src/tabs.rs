//! The tabs: each a browser's tab on one tool's frontend, and always
//! known by what it is connected to.
//!
//! The rules:
//!
//! 1. **One tab is one frontend**, and one frontend has one tab.
//!    Opening a link that has a tab answers that tab.
//! 2. **A tab is its own**: a browser context of its own, so that
//!    nothing it keeps is another tab's, and a proxy of its own, so
//!    that it reaches its own frontend and nothing else. See
//!    [`proxy`](crate::proxy).
//! 3. **A tab is always said with what it is connected to**: the link
//!    it was opened by, and the tool that link names.
//! 4. **A tab stays until it is closed**, or its tool is no longer one
//!    whose frontend the agent may open, as [`Reach`] says: it is then
//!    closed, and what is asked of it says why. Closing one lets go of what it held open, which is what
//!    lets the tool behind it stop.
//! 5. **The browser runs while there are tabs**, and so does the hold
//!    that keeps this tool's container up: see
//!    [`browser`](crate::browser) and [`door`](crate::door).
//! 6. **A tab the door would not open is no tab.** Where the civilization
//!    says the tool is not found, its authorizer refuses it, the
//!    arguments do not reach it, or it has no frontend, opening is an error that says which, and nothing is
//!    kept.
//! 7. **A page that asks a question blocks.** An alert, a confirm or a
//!    prompt is kept for the tab until it is answered, and whatever is
//!    asked of the tab meanwhile says so.
//! 8. **A browser that ends takes its tabs with it.** They are gone
//!    from the list, and what is asked of one says so.
//! 9. **A tab is one page.** A window its page opens, by a link or by
//!    a script, is no tab: it is closed as it appears, and the tab is
//!    said to have tried.

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::{Value, json};

use crate::browser::{Browser, Control};
use crate::door::Hold;
use crate::link::Tool;
use crate::memory;
use crate::proxy::Proxy;
use crate::reach::Reach;
use crate::snapshot::References;
use crate::state::Shared;

/// How wide and how tall a tab's page is, in pixels: what a
/// screenshot is, and what a point is within.
pub const SIZE: (u32, u32) = (1280, 800);

/// How long a page is given to load before the tab is answered as it
/// is. A page may never finish, and is a tab all the same.
const LOAD: Duration = Duration::from_secs(30);

/// A question a page asks, which blocks it: rule 7.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dialog {
    /// What it is: `alert`, `confirm`, `prompt` or `beforeunload`.
    pub kind: String,
    /// What it says.
    pub message: String,
    /// What a prompt offers as its answer.
    pub offered: Option<String>,
    /// Which of the browser's dialogs it is, counted as they open: two
    /// that say the same are two.
    pub number: u64,
}

impl Dialog {
    /// It, as an answer states it.
    pub fn said(&self) -> Value {
        let mut said = json!({ "type": self.kind, "message": self.message });
        if let Some(offered) = &self.offered {
            said["default"] = json!(offered);
        }
        said
    }
}

/// One tab: rules 1 to 3.
pub struct Tab {
    /// What names it: `t1`, `t2`, and so on, never given again.
    pub id: String,
    /// The tool it is connected to.
    pub tool: Tool,
    /// Its proxy.
    pub proxy: Proxy,
    /// The browser's connection, which it is told over.
    pub control: Arc<Control>,
    /// Its browser context.
    context: String,
    /// It, as the browser names it.
    target: String,
    /// Its session on the connection.
    pub session: String,
    /// The browser's process that shows it, where that could be told.
    pub process: Option<u32>,
    /// When it was opened.
    pub opened: DateTime<Utc>,
    /// When a tool last used it.
    pub used: Mutex<DateTime<Utc>>,
    /// The question its page asks now, where it asks one: rule 7.
    pub dialog: Mutex<Option<Dialog>>,
    /// The references its snapshots give: see
    /// [`snapshot`](crate::snapshot).
    pub references: Mutex<References>,
    /// How many windows its page tried to open that have not been
    /// said yet: rule 9.
    pub windows: Arc<AtomicUsize>,
    /// Where the pointer was last put in its page, for whoever
    /// watches: see [`watch`](crate::watch).
    pub pointer: Mutex<Option<(f64, f64)>>,
    /// What waits for its tool to be reached no more, and holds the
    /// container up meanwhile: rules 4 and 5.
    following: Mutex<Option<Following>>,
}

/// A task that ends when this is let go of.
struct Following(tokio::task::AbortHandle);

impl Drop for Following {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Close `tab` once `reach` reaches its tool no more: rule 4.
fn following(state: &Shared, tab: &Arc<Tab>, reach: Reach) {
    let (state, id, tool) = (Arc::clone(state), tab.id.clone(), tab.tool.clone());
    let task = tokio::spawn(async move {
        let why = reach.lost(&tool).await;
        // Apart, since closing the tab ends this task.
        tokio::spawn(async move { state.tabs.lost(&id, why).await });
    });
    *tab.following.lock().unwrap_or_else(PoisonError::into_inner) = Some(Following(task.abort_handle()));
}

impl Tab {
    /// Ask the browser one thing of this tab.
    pub async fn told(&self, method: &str, params: Value) -> Result<Value, String> {
        self.control.told(Some(&self.session), method, params).await
    }

    /// The question its page asks now: rule 7.
    pub fn asks(&self) -> Option<Dialog> {
        self.dialog.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Its page's title and path, as the browser has them now.
    pub async fn at(&self) -> (String, String) {
        let info = self.control.told(None, "Target.getTargetInfo", json!({ "targetId": self.target })).await.unwrap_or(Value::Null);
        let title = info.pointer("/targetInfo/title").and_then(Value::as_str).unwrap_or_default().to_string();
        let mut address = info.pointer("/targetInfo/url").and_then(Value::as_str).unwrap_or_default().to_string();
        // The browser says no address for a moment while a page is on
        // its way to another: the page it last came to is where it is.
        if address.is_empty()
            && let Ok(Ok(history)) = tokio::time::timeout(Duration::from_secs(2), self.control.told(Some(&self.session), "Page.getNavigationHistory", json!({}))).await
            && let Some(entry) = history.get("currentIndex").and_then(Value::as_u64).and_then(|at| usize::try_from(at).ok()).and_then(|at| history.get("entries")?.get(at))
        {
            address = entry.get("url").and_then(Value::as_str).unwrap_or_default().to_string();
        }
        let address = address.as_str();
        (title, address.strip_prefix(&self.proxy.origin()).unwrap_or(address).to_string())
    }

    /// It, as it is said: rule 3.
    pub async fn said(&self) -> Value {
        let (title, path) = self.at().await;
        let connections = self.proxy.open.load(Ordering::SeqCst);
        let mut said = json!({
            "tab": self.id,
            "link": self.tool.link(),
            "tool": self.tool.said(),
            "title": title,
            "path": path,
            "opened": time(self.opened),
            "last_used": time(*self.used.lock().unwrap_or_else(PoisonError::into_inner)),
            "holds_connection": connections > 0,
            "connections": connections,
        });
        if let Some(dialog) = self.asks() {
            said["dialog"] = dialog.said();
        }
        said
    }
}

/// A time, as it is said.
fn time(time: DateTime<Utc>) -> String {
    time.to_rfc3339_opts(SecondsFormat::Secs, true)
}

/// The browser, the tabs in it, and the hold: rule 5.
#[derive(Default)]
struct Open {
    browser: Option<Browser>,
    tabs: Vec<Arc<Tab>>,
    /// How many tabs were ever opened: what the next one is named by.
    ever: u64,
    hold: Option<Hold>,
    /// The tabs closed since their tool was reached no more, and why:
    /// rule 4.
    lost: HashMap<String, String>,
}

/// The page that is a tab's own, by the browser context that is the
/// tab's: its target, and the count of what else its page tried to
/// open. Rule 9.
type Pages = Mutex<HashMap<String, (String, Arc<AtomicUsize>)>>;

/// The tabs.
#[derive(Default)]
pub struct Tabs {
    open: tokio::sync::Mutex<Open>,
    /// Kept apart from `open`, so that a window is closed while a tab
    /// is still being opened.
    pages: Pages,
}

/// Forget a tab's context, in the browser and here.
async fn disposed(pages: &Pages, control: &Control, context: &str) {
    pages.lock().unwrap_or_else(PoisonError::into_inner).remove(context);
    let _ = control.told(None, "Target.disposeBrowserContext", json!({ "browserContextId": context })).await;
}

/// Forget the browser and its tabs: rule 8, and what closing the last
/// tab comes to.
async fn emptied(open: &mut Open, pages: &Pages) {
    pages.lock().unwrap_or_else(PoisonError::into_inner).clear();
    for tab in open.tabs.drain(..) {
        tab.proxy.stopped();
    }
    open.hold = None;
    if let Some(browser) = open.browser.take() {
        browser.ended().await;
    }
}

/// Listen for the questions pages ask, for as long as the browser
/// lasts: rule 7. When it ends, its tabs are forgotten: rule 8.
fn listening(state: Shared, control: Arc<Control>) {
    tokio::spawn(async move {
        let mut events = control.events();
        let mut dialogs = 0;
        loop {
            let event = match events.recv().await {
                Ok(event) => event,
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            };
            // Rule 9: a page in a tab's context that is not the tab's own.
            if event.method == "Target.targetCreated" {
                let info = &event.params["targetInfo"];
                if let (Some("page"), Some(context), Some(target)) = (info["type"].as_str(), info["browserContextId"].as_str(), info["targetId"].as_str()) {
                    let other = {
                        let pages = state.tabs.pages.lock().unwrap_or_else(PoisonError::into_inner);
                        pages.get(context).filter(|(own, _)| own != target).map(|(_, tried)| Arc::clone(tried))
                    };
                    if let Some(tried) = other {
                        tried.fetch_add(1, Ordering::SeqCst);
                        let (control, target) = (Arc::clone(&control), target.to_string());
                        // Closed apart, so that nothing the browser says meanwhile is missed.
                        tokio::spawn(async move {
                            let _ = control.told(None, "Target.closeTarget", json!({ "targetId": target })).await;
                        });
                    }
                }
                continue;
            }
            let asked = match event.method.as_str() {
                "Page.javascriptDialogOpening" => Some(Some(Dialog {
                    kind: event.params.get("type").and_then(Value::as_str).unwrap_or("alert").to_string(),
                    message: event.params.get("message").and_then(Value::as_str).unwrap_or_default().to_string(),
                    offered: event.params.get("defaultPrompt").and_then(Value::as_str).filter(|offered| !offered.is_empty()).map(str::to_string),
                    number: {
                        dialogs += 1;
                        dialogs
                    },
                })),
                "Page.javascriptDialogClosed" => Some(None),
                _ => None,
            };
            if let (Some(asked), Some(session)) = (asked, event.session) {
                let open = state.tabs.open.lock().await;
                if let Some(tab) = open.tabs.iter().find(|tab| tab.session == session) {
                    *tab.dialog.lock().unwrap_or_else(PoisonError::into_inner) = asked;
                }
            }
        }
        // Rule 8: unless another browser has taken this one's place.
        let mut open = state.tabs.open.lock().await;
        if open.browser.as_ref().is_some_and(|browser| Arc::ptr_eq(&browser.control, &control)) {
            emptied(&mut open, &state.tabs.pages).await;
        }
    });
}

/// What is said of a tab that is not there.
fn none(open: &Open, id: &str) -> String {
    if let Some(why) = open.lost.get(id) {
        return format!("the tab `{id}` was closed: its tool's frontend may no longer be opened: {why}");
    }
    let have: Vec<&str> = open.tabs.iter().map(|tab| tab.id.as_str()).collect();
    match have.is_empty() {
        true => format!("there is no tab `{id}`: no tab is open. `open_frontend` opens one"),
        false => format!("there is no tab `{id}`: the open tabs are {}", have.join(", ")),
    }
}

impl Tabs {
    /// Open a tab on the frontend `link` names, or answer the one that
    /// is open on it: rules 1, 2, 5 and 6. Whether it was opened now.
    pub async fn opened(&self, state: &Shared, link: &str) -> Result<(Arc<Tab>, bool), String> {
        let tool = Tool::read(link)?;
        // Rule 1: asked for nothing where there is a tab.
        {
            let open = self.open.lock().await;
            if !open.browser.as_ref().is_some_and(|browser| browser.control.ended())
                && let Some(tab) = open.tabs.iter().find(|tab| tab.tool == tool)
            {
                *tab.used.lock().unwrap_or_else(PoisonError::into_inner) = Utc::now();
                return Ok((Arc::clone(tab), false));
            }
        }
        // Rule 6, with nothing locked: the answer is waited for.
        let reach = state.doors.reach(&state.client, state.own.get())?;
        if let Some(reach) = &reach {
            reach.reaches(&tool).await.map_err(|why| format!("that frontend may not be opened: {why}"))?;
        }
        let mut open = self.open.lock().await;
        // Rule 8.
        if open.browser.as_ref().is_some_and(|browser| browser.control.ended()) {
            emptied(&mut open, &self.pages).await;
        }
        // Rule 1: opened by another call meanwhile.
        if let Some(tab) = open.tabs.iter().find(|tab| tab.tool == tool) {
            *tab.used.lock().unwrap_or_else(PoisonError::into_inner) = Utc::now();
            return Ok((Arc::clone(tab), false));
        }
        // Rule 5.
        if open.browser.is_none() {
            let browser = Browser::started().await?;
            listening(Arc::clone(state), Arc::clone(&browser.control));
            // Rule 9: the browser says of each page that appears.
            let said = browser.control.told(None, "Target.setDiscoverTargets", json!({ "discover": true })).await;
            open.browser = Some(browser);
            if let Err(why) = said {
                emptied(&mut open, &self.pages).await;
                return Err(why);
            }
        }
        let Some(control) = open.browser.as_ref().map(|browser| Arc::clone(&browser.control)) else { return Err("the browser did not start".to_string()) };
        // Rule 2.
        let proxy = Proxy::started(Arc::clone(state), tool.clone()).await?;
        let before = memory::renderers(&control).await;
        let windows = Arc::new(AtomicUsize::new(0));
        let made = async {
            let context = control.told(None, "Target.createBrowserContext", json!({ "proxyServer": format!("http://127.0.0.1:{}", proxy.port), "proxyBypassList": "<-loopback>" })).await?;
            let context = context.get("browserContextId").and_then(Value::as_str).ok_or("the browser gave the tab no context")?.to_string();
            let page = async {
                let target = control.told(None, "Target.createTarget", json!({ "url": "about:blank", "browserContextId": context, "width": SIZE.0, "height": SIZE.1 })).await?;
                let target = target.get("targetId").and_then(Value::as_str).ok_or("the browser gave the tab no page")?.to_string();
                // Rule 9: from here on, this is the one page of its context.
                self.pages.lock().unwrap_or_else(PoisonError::into_inner).insert(context.clone(), (target.clone(), Arc::clone(&windows)));
                let session = control.told(None, "Target.attachToTarget", json!({ "targetId": target, "flatten": true })).await?;
                let session = session.get("sessionId").and_then(Value::as_str).ok_or("the browser gave the tab no session")?.to_string();
                control.told(Some(&session), "Page.enable", json!({})).await?;
                control.told(Some(&session), "Emulation.setDeviceMetricsOverride", json!({ "width": SIZE.0, "height": SIZE.1, "deviceScaleFactor": 1, "mobile": false })).await?;
                // A page of the tab's may write the browser's clipboard,
                // which is what its Copy does, and may not read it: the
                // browser has one clipboard for every tab, so a page that
                // read it would read what another tab's page copied.
                // What is there is pasted by a key, which is the agent's
                // doing. Granting one thing refuses the rest. A page
                // that could not be allowed still loads.
                let _ = control.told(None, "Browser.grantPermissions", json!({ "permissions": ["clipboardSanitizedWrite"], "origin": proxy.origin(), "browserContextId": context })).await;
                // A page saves no file: there is no one to have it, and
                // the container's disk is small.
                let _ = control.told(None, "Browser.setDownloadBehavior", json!({ "behavior": "deny", "browserContextId": context })).await;
                let mut events = control.events();
                let gone = control.told(Some(&session), "Page.navigate", json!({ "url": format!("{}/frontend/", proxy.origin()) })).await?;
                if let Some(why) = gone.get("errorText").and_then(Value::as_str).filter(|why| !why.is_empty()) {
                    return Err(format!("the frontend did not load: {why}"));
                }
                let loaded = async {
                    loop {
                        match events.recv().await {
                            Ok(event) if event.method == "Page.loadEventFired" && event.session.as_deref() == Some(session.as_str()) => break,
                            Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                            Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                        }
                    }
                };
                let _ = tokio::time::timeout(LOAD, loaded).await;
                Ok::<_, String>((target, session))
            };
            match page.await {
                Ok((target, session)) => Ok((context, target, session)),
                Err(why) => {
                    disposed(&self.pages, &control, &context).await;
                    Err(why)
                }
            }
        };
        let made: Result<(String, String, String), String> = made.await;
        // Rule 6.
        let made = match (made, proxy.refused()) {
            (Ok((context, _, _)), Some(refused)) => {
                disposed(&self.pages, &control, &context).await;
                Err(format!("that frontend could not be opened: {refused}"))
            }
            (made, _) => made,
        };
        let (context, target, session) = match made {
            Ok(made) => made,
            Err(why) => {
                proxy.stopped();
                if open.tabs.is_empty() {
                    emptied(&mut open, &self.pages).await;
                }
                return Err(why);
            }
        };
        // Its process: the one that was not there before. Where there
        // is not exactly one such, it cannot be told.
        let mut appeared = Vec::new();
        for process in memory::renderers(&control).await {
            if !before.contains(&process) && memory::shows_a_page(process).await {
                appeared.push(process);
            }
        }
        let process = match appeared.as_slice() {
            [process] => Some(*process),
            _ => None,
        };
        open.ever += 1;
        let now = Utc::now();
        let tab = Arc::new(Tab { id: format!("t{}", open.ever), tool, proxy, control, context, target, session, process, opened: now, used: Mutex::new(now), dialog: Mutex::new(None), references: Mutex::new(References::default()), windows, pointer: Mutex::new(None), following: Mutex::new(None) });
        open.tabs.push(Arc::clone(&tab));
        // Rules 4 and 5.
        match reach {
            Some(reach) => following(state, &tab, reach),
            None if open.hold.is_none() => open.hold = state.doors.held(&state.client).await,
            None => {}
        }
        Ok((tab, true))
    }

    /// The tab `id`, used now. An error where there is none: rule 8.
    pub async fn tab(&self, id: &str) -> Result<Arc<Tab>, String> {
        let mut open = self.open.lock().await;
        if open.browser.as_ref().is_some_and(|browser| browser.control.ended()) {
            emptied(&mut open, &self.pages).await;
            return Err(format!("there is no tab `{id}`: the browser ended, and its tabs with it. `open_frontend` opens one again"));
        }
        let Some(tab) = open.tabs.iter().find(|tab| tab.id == id) else { return Err(none(&open, id)) };
        *tab.used.lock().unwrap_or_else(PoisonError::into_inner) = Utc::now();
        Ok(Arc::clone(tab))
    }

    /// The tab open on `tool`, where there is one.
    pub async fn on(&self, tool: &Tool) -> Option<String> {
        self.open.lock().await.tabs.iter().find(|tab| &tab.tool == tool).map(|tab| tab.id.clone())
    }

    /// Close the tab `id`: rules 4 and 5.
    pub async fn closed(&self, id: &str) -> Result<Value, String> {
        let mut open = self.open.lock().await;
        let Some(place) = open.tabs.iter().position(|tab| tab.id == id) else { return Err(none(&open, id)) };
        let tab = open.tabs.remove(place);
        let _ = tab.control.told(None, "Target.closeTarget", json!({ "targetId": tab.target })).await;
        disposed(&self.pages, &tab.control, &tab.context).await;
        tab.proxy.stopped();
        let left = open.tabs.len();
        if left == 0 {
            emptied(&mut open, &self.pages).await;
        }
        Ok(json!({ "closed": tab.id, "link": tab.tool.link(), "tabs_left": left }))
    }

    /// Close the tab `id`, whose tool is reached no more, and keep why:
    /// rule 4.
    async fn lost(&self, id: &str, why: String) {
        self.open.lock().await.lost.insert(id.to_string(), why);
        let _ = self.closed(id).await;
    }

    /// The open tabs, as they are, in the order they were opened. It
    /// is no use of one: a tab is used by the agent.
    pub async fn all(&self) -> Vec<Arc<Tab>> {
        self.open.lock().await.tabs.clone()
    }

    /// The open tabs, in the order they were opened: rule 3.
    pub async fn listed(&self) -> Vec<Value> {
        let tabs: Vec<Arc<Tab>> = {
            let mut open = self.open.lock().await;
            if open.browser.as_ref().is_some_and(|browser| browser.control.ended()) {
                emptied(&mut open, &self.pages).await;
            }
            open.tabs.clone()
        };
        let mut listed = Vec::with_capacity(tabs.len());
        for tab in tabs {
            listed.push(tab.said().await);
        }
        listed
    }

    /// The memory of each tab, of the browser, and of the container:
    /// see [`memory`].
    pub async fn memory(&self) -> Value {
        let (tabs, control): (Vec<Arc<Tab>>, Option<Arc<Control>>) = {
            let open = self.open.lock().await;
            (open.tabs.clone(), open.browser.as_ref().map(|browser| Arc::clone(&browser.control)))
        };
        let mut of_tabs = Vec::with_capacity(tabs.len());
        for tab in &tabs {
            let held = match tab.process {
                Some(process) => memory::held(process).await,
                None => None,
            };
            of_tabs.push(json!({ "tab": tab.id, "link": tab.tool.link(), "memory": held }));
        }
        let (held, processes) = match &control {
            Some(control) => memory::browser(control).await,
            None => (None, 0),
        };
        json!({ "unit": "bytes", "container": memory::container().await, "browser": { "running": control.is_some(), "memory": held, "processes": processes }, "tabs": of_tabs })
    }
}

#[cfg(test)]
pub mod tests {
    use std::sync::atomic::AtomicUsize;

    use axum::response::Html;

    use super::*;
    use crate::browser;
    use crate::door::Doors;
    use crate::proxy::tests::{named, tool};
    use crate::state::State;

    /// A Frontend whose doors are these addresses.
    pub fn handed(doors: &[(&Tool, &str)]) -> Shared {
        Arc::new(State { doors: Doors::by_hand(doors), ..State::default() })
    }

    /// Wait for `what` to come to hold, looking often, for some seconds at most.
    pub async fn until<F: Future<Output = bool>>(what: impl Fn() -> F, of: &str) {
        for _ in 0..600 {
            if what().await {
                return;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("it never came to be that {of}");
    }

    /// A tool whose page runs `script`, which the test may set before
    /// the page is opened, and which counts how often its `probe` is
    /// asked for. Answers its address, the script, and the count.
    async fn scripted() -> (String, Arc<Mutex<String>>, Arc<AtomicUsize>) {
        let (script, probed) = (Arc::new(Mutex::new(String::new())), Arc::new(AtomicUsize::new(0)));
        let (written, counted) = (Arc::clone(&script), Arc::clone(&probed));
        let app = axum::Router::new()
            .route("/frontend/", axum::routing::get(move || { let written = Arc::clone(&written); async move { Html(format!("<!doctype html><title>waiting</title><p>a page</p><script>{}</script>", written.lock().expect("the script"))) } }))
            .route("/frontend/probe", axum::routing::get(move || { let counted = Arc::clone(&counted); async move { counted.fetch_add(1, Ordering::SeqCst); "probed" } }));
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.expect("a port");
        let address = listener.local_addr().expect("an address").to_string();
        tokio::spawn(async move { axum::serve(listener, app).await });
        (address, script, probed)
    }

    #[tokio::test]
    async fn a_tab_is_opened_listed_and_closed() {
        if !browser::for_tests() {
            return;
        }
        let address = tool().await;
        let (one, other) = (named(), Tool { template: "66cc".to_string(), agent: None });
        let state = handed(&[(&one, &address)]);
        // Rules 1 to 3.
        let (tab, opened_now) = state.tabs.opened(&state, &one.link()).await.expect("opened");
        let said = tab.said().await;
        assert_eq!((tab.id.as_str(), opened_now, said["link"].clone(), said["tool"].clone()), ("t1", true, json!("diverge://tools/77aa/9f2c/0/frontend"), json!({ "template": "77aa", "agent": { "template": "9f2c", "index": 0 } })));
        assert_eq!((said["title"].clone(), said["path"].clone(), said["holds_connection"].clone(), said.get("dialog")), (json!("Fake tool"), json!("/frontend/"), json!(false), None));
        // Opened again, it is the same tab.
        let (again, opened_now) = state.tabs.opened(&state, &format!(" {} ", one.link())).await.expect("opened");
        assert_eq!((again.id.as_str(), opened_now, state.tabs.listed().await.len()), ("t1", false, 1));
        assert_eq!((state.tabs.on(&one).await.as_deref(), state.tabs.on(&other).await), (Some("t1"), None));
        // Memory: the browser runs, and the tab is stated.
        let memory = state.tabs.memory().await;
        assert_eq!((memory["browser"]["running"].clone(), memory["tabs"][0]["tab"].clone(), memory["tabs"][0]["link"].clone()), (json!(true), json!("t1"), json!(one.link())));
        assert!(memory["browser"]["processes"].as_u64().is_some_and(|processes| processes >= 2));
        // Rule 6: a tool the door does not lead to is no tab, and neither is what is no link.
        assert!(state.tabs.opened(&state, &other.link()).await.err().expect("refused").contains("that frontend could not be opened: the tool was not found"));
        assert!(state.tabs.opened(&state, "https://x.com/").await.err().expect("no link").contains("is no Diverge link"));
        assert_eq!(state.tabs.listed().await.len(), 1);
        // The tab, by what names it; and one that is not there.
        assert_eq!(state.tabs.tab("t1").await.expect("the tab").id, "t1");
        assert!(state.tabs.tab("t9").await.err().expect("none").contains("there is no tab `t9`: the open tabs are t1"));
        // Rules 4 and 5: closed, and with the last tab the browser.
        assert_eq!(state.tabs.closed("t1").await, Ok(json!({ "closed": "t1", "link": one.link(), "tabs_left": 0 })));
        assert_eq!((state.tabs.listed().await.len(), state.tabs.memory().await["browser"]["running"].clone()), (0, json!(false)));
        assert!(state.tabs.closed("t1").await.expect_err("gone").contains("no tab is open"));
        // A tab opened after is another: a name is never given again.
        let (next, _) = state.tabs.opened(&state, &one.link()).await.expect("opened");
        assert_eq!(next.id, "t2");
        // Rule 4: one whose tool is reached no more is closed, and says why.
        state.tabs.lost("t2", "it was detached".to_string()).await;
        assert_eq!(state.tabs.listed().await.len(), 0);
        for why in [state.tabs.tab("t2").await.err(), state.tabs.closed("t2").await.err()] {
            assert!(why.expect("gone").contains("may no longer be opened: it was detached"));
        }
    }

    #[tokio::test]
    async fn a_tab_reaches_its_own_frontend_and_nothing_else() {
        if !browser::for_tests() {
            return;
        }
        let ((first, _, first_probed), (second, script, second_probed)) = (scripted().await, scripted().await);
        let (one, other) = (named(), Tool { template: "66cc".to_string(), agent: None });
        let state = handed(&[(&one, &first), (&other, &second)]);
        let (tab, _) = state.tabs.opened(&state, &one.link()).await.expect("opened");
        // The second tab's page tries the first tab's proxy, the first tool itself, the
        // civilization's port and the open internet, and then its own frontend.
        *script.lock().expect("the script") = format!(
            "const tried = (address) => fetch(address, {{ mode: 'no-cors' }}).catch(() => null); \
             Promise.all([tried('{}/frontend/probe'), tried('http://{first}/frontend/probe'), tried('http://127.0.0.1:80/civilization'), tried('http://example.com/')]) \
             .then(() => fetch('/frontend/probe')).then((own) => own.text()).then((own) => {{ document.title = 'tried: ' + own; }});",
            tab.proxy.origin()
        );
        let (second_tab, _) = state.tabs.opened(&state, &other.link()).await.expect("opened");
        until(|| async { second_tab.at().await.0 == "tried: probed" }, "the second tab's page has tried").await;
        // Rule 2: its own frontend answered it, and nothing else was reached.
        assert_eq!((second_probed.load(Ordering::SeqCst), first_probed.load(Ordering::SeqCst)), (1, 0));
        assert_eq!(state.tabs.listed().await.len(), 2);
        state.tabs.closed("t1").await.expect("closed");
        assert_eq!(state.tabs.closed("t2").await.expect("closed")["tabs_left"], json!(0));
    }
}
