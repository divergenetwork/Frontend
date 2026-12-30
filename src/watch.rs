//! The tool's own frontend: where a person watches what the agent
//! does with its tabs.
//!
//! The rules:
//!
//! 1. **It is for watching, and for nothing else.** Every route of it
//!    is a `GET`, and nothing a watcher sends is done to a page: there
//!    is no route that clicks, types, opens or closes. Which tab is
//!    shown is the one thing a watcher chooses, and it changes nothing
//!    for the agent.
//! 2. **It shows the tabs**: each with what it is connected to, its
//!    page's title and path, and which the agent used last.
//! 3. **It shows one tab's page**, as the browser shows it: the one
//!    the agent used last, or the one the watcher chose. The page is
//!    shown again whenever it has changed, and only while someone
//!    watches: with no watcher, the tool does none of this.
//! 4. **It shows what the agent does**: each call of a tool, as it
//!    ends, with what it was done to and where the pointer was put.
//!    What the agent typed or filled in is said by its length, and
//!    never as itself: a page hides a secret that is typed into it,
//!    and so does this.
//! 5. **Watching starts nothing.** It opens no tab and starts no
//!    browser. A watcher is an open request, which keeps the tool's
//!    container up as any open request does.
//! 6. **Nothing is kept.** The last few things done are held in
//!    memory, for a watcher who arrives late, and are gone when the
//!    tool stops.
//! 7. **The agent does not open it.** It shows what the agent's own
//!    tabs show, to a person.

use std::collections::VecDeque;
use std::convert::Infallible;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::extract::{Query, State};
use axum::http::{HeaderValue, header};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::get;
use bytes::Bytes;
use chrono::{SecondsFormat, Utc};
use rmcp::model::JsonObject;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::{Mutex, broadcast, mpsc};

use crate::link::Tool;
use crate::snapshot::{self, References};
use crate::state::Shared;
use crate::tabs::Tab;

/// The page a watcher is given.
const PAGE: &str = include_str!("watch.html");

/// How many of the last things done are held: rule 6.
const KEPT: usize = 100;

/// How often a watched page is looked at for a change: rule 3.
const LOOK: Duration = Duration::from_millis(400);

/// How often the memory is said again, counted in looks; and a
/// watcher that would hear nothing then is sent a line, so that one
/// that has gone is found to have.
const LINE_EVERY: u32 = 12;

/// The tools that put the pointer somewhere: rule 4.
const POINTING: [&str; 4] = ["click", "click_at", "drag_at", "scroll_at"];

/// What the agent did: rules 4 and 6.
pub struct Activity {
    kept: Mutex<VecDeque<Value>>,
    ever: AtomicU64,
    told: broadcast::Sender<Value>,
}

impl Default for Activity {
    fn default() -> Activity {
        Activity { kept: Mutex::new(VecDeque::new()), ever: AtomicU64::new(0), told: broadcast::channel(256).0 }
    }
}

impl Activity {
    /// One thing done: kept, and told to whoever watches.
    async fn done(&self, mut did: Value) {
        // Numbered, kept and told together, so that a watcher who arrives
        // meanwhile has it once, and all have them in order.
        let mut kept = self.kept.lock().await;
        did["number"] = json!(self.ever.fetch_add(1, Ordering::SeqCst) + 1);
        did["at"] = json!(Utc::now().to_rfc3339_opts(SecondsFormat::Secs, true));
        if kept.len() == KEPT {
            kept.pop_front();
        }
        kept.push_back(did.clone());
        // No one watching is no one to tell.
        let _ = self.told.send(did);
    }

    /// The last things done, oldest first, and what is done from now.
    async fn watched(&self) -> (Vec<Value>, broadcast::Receiver<Value>) {
        // Taken together, so that nothing is both or neither.
        let kept = self.kept.lock().await;
        (kept.iter().cloned().collect(), self.told.subscribe())
    }
}

/// How long a text is, said in its place: rule 4.
fn length(text: &str) -> String {
    match text.chars().count() {
        1 => "1 character".to_string(),
        count => format!("{count} characters"),
    }
}

/// A number of an argument, as it is said: whole where it is whole.
fn number(arguments: &JsonObject, named: &str) -> String {
    match arguments.get(named).and_then(Value::as_f64) {
        Some(number) if number.fract() == 0.0 => format!("{number:.0}"),
        Some(number) => format!("{number:.1}"),
        None => "?".to_string(),
    }
}

/// What a field is, and what it is set to, as it is said: rule 4. A
/// choice, which is one of what the page offers, is said; what is
/// written is said by its length.
fn filled(references: Option<&References>, reference: &str, value: &str) -> String {
    let label = references.and_then(|references| references.label(reference)).unwrap_or_else(|| reference.to_string());
    let chosen = ["checkbox", "radio", "switch", "combobox", "listbox"].iter().any(|role| label.starts_with(role));
    match chosen {
        true => format!("{label} to {value}"),
        false => format!("{label} with {}", length(value)),
    }
}

/// A call of a tool, as a watcher is told of it: rule 4. `references`
/// are those of the tab it names, where it names one that is open.
fn described(name: &str, arguments: &JsonObject, references: Option<&References>) -> String {
    let text = |named: &str| arguments.get(named).and_then(Value::as_str).unwrap_or_default();
    let so = |named: &str| arguments.get(named).and_then(Value::as_bool).unwrap_or(false);
    let label = |reference: &str| references.and_then(|references| references.label(reference)).unwrap_or_else(|| reference.to_string());
    let of = |a: &str, b: &str| format!("{},{}", number(arguments, a), number(arguments, b));
    let what = match name {
        "open_frontend" => text("link").to_string(),
        "click" => format!("{}{}", label(text("ref")), if so("double") { ", twice" } else { "" }),
        "fill" => filled(references, text("ref"), text("value")),
        "fill_form" => arguments
            .get("fields")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|field| filled(references, field.get("ref").and_then(Value::as_str).unwrap_or_default(), field.get("value").and_then(Value::as_str).unwrap_or_default()))
            .collect::<Vec<_>>()
            .join("; "),
        "type_text" => format!("{}{}", length(text("text")), if so("submit") { ", then Enter" } else { "" }),
        "press_key" => text("key").to_string(),
        "click_at" => {
            let button = arguments.get("button").and_then(Value::as_str).filter(|button| *button != "left").map(|button| format!(", {button}")).unwrap_or_default();
            let count = arguments.get("count").and_then(Value::as_u64).filter(|count| *count > 1).map(|count| format!(", {count} times")).unwrap_or_default();
            format!("{}{button}{count}", of("x", "y"))
        }
        "drag_at" => format!("{} to {}", of("from_x", "from_y"), of("to_x", "to_y")),
        "scroll_at" => format!("{} by {},{}", of("x", "y"), arguments.get("dx").map_or_else(|| "0".to_string(), |_| number(arguments, "dx")), arguments.get("dy").map_or_else(|| "0".to_string(), |_| number(arguments, "dy"))),
        "navigate" => arguments.get("path").or_else(|| arguments.get("to")).and_then(Value::as_str).unwrap_or_default().to_string(),
        "wait_for" => match (arguments.get("text").and_then(Value::as_str), arguments.get("text_gone").and_then(Value::as_str)) {
            (Some(text), _) => format!("\"{text}\""),
            (None, Some(text)) => format!("\"{text}\" to go"),
            (None, None) => String::new(),
        },
        "handle_dialog" => format!("{}{}", if so("accept") { "accept" } else { "dismiss" }, arguments.get("text").and_then(Value::as_str).map(|text| format!(", with {}", length(text))).unwrap_or_default()),
        "zoom" => format!("{} to {}", of("x0", "y0"), of("x1", "y1")),
        _ => String::new(),
    };
    match what.is_empty() {
        true => name.to_string(),
        false => format!("{name} {what}"),
    }
}

/// What is known of a call before it is made: what it will be said
/// as, and the tab it names. A reference is good only until the page
/// changes, so what it is of is read first.
pub struct Call {
    name: String,
    said: String,
    tab: Option<String>,
    link: Option<String>,
    from: Option<(f64, f64)>,
}

/// A call, about to be made: rule 4.
pub async fn before(state: &Shared, name: &str, arguments: &JsonObject) -> Call {
    let named = arguments.get("tab").and_then(Value::as_str);
    let tab = match named {
        Some(named) => state.tabs.all().await.into_iter().find(|tab| tab.id == named),
        None => None,
    };
    let from = match name {
        "drag_at" => arguments.get("from_x").and_then(Value::as_f64).zip(arguments.get("from_y").and_then(Value::as_f64)),
        _ => None,
    };
    let references = match &tab {
        Some(tab) => Some(tab.references.lock().await),
        None => None,
    };
    Call { name: name.to_string(), said: described(name, arguments, references.as_deref()), tab: named.map(str::to_string), link: arguments.get("link").and_then(Value::as_str).map(str::to_string), from }
}

/// A call, made: told to whoever watches, and kept. `refused` is why
/// it was not done, where it was not. Rule 4.
pub async fn after(state: &Shared, call: Call, refused: Option<&str>) {
    let tabs = state.tabs.all().await;
    // The tab a frontend was opened in is known only now.
    let tab = match (&call.tab, &call.link) {
        (Some(tab), _) => tabs.iter().find(|open| &open.id == tab),
        (None, Some(link)) => Tool::read(link).ok().and_then(|tool| tabs.iter().find(|open| open.tool == tool)),
        (None, None) => None,
    };
    let mut did = json!({ "tool": call.name, "said": call.said, "tab": tab.map(|tab| tab.id.clone()).or(call.tab) });
    if let Some(refused) = refused {
        did["refused"] = json!(refused);
    }
    if let (true, None, Some((x, y))) = (POINTING.contains(&call.name.as_str()), refused, tab.and_then(|tab| *tab.pointer.borrow())) {
        did["point"] = json!([x, y]);
        did["pressed"] = json!(call.name != "scroll_at");
        if let Some((x, y)) = call.from {
            did["from"] = json!([x, y]);
        }
    }
    state.activity.done(did).await;
}

/// The tabs, as a watcher is told of them: rule 2. `chosen` is the tab
/// the watcher asked for. What is shown is that one while it is open,
/// and the one the agent used last where it is not, or none was.
async fn tabs(state: &Shared, chosen: Option<&str>) -> (Value, Option<Arc<Tab>>) {
    let open = state.tabs.all().await;
    let last = open.iter().max_by_key(|tab| *tab.used.borrow()).cloned();
    let shown = chosen.and_then(|chosen| open.iter().find(|tab| tab.id == chosen).cloned()).or_else(|| last.clone());
    let mut said = Vec::with_capacity(open.len());
    for tab in &open {
        let mut tab = tab.said().await;
        if let Some(of) = tab.as_object_mut() {
            of.remove("tool");
        }
        said.push(tab);
    }
    let agent = state.own.get().map(|own| json!({ "template": own.agent.template, "index": own.agent.index, "name": own.agent.name }));
    (json!({ "tabs": said, "last_used": last.map(|tab| tab.id.clone()), "shown": shown.as_ref().map(|tab| tab.id.clone()), "follows": chosen.is_none(), "agent": agent, "size": [crate::tabs::SIZE.0, crate::tabs::SIZE.1] }), shown)
}

/// One event of the stream, as the bytes of it.
fn event(kind: &str, of: &Value) -> Bytes {
    Bytes::from(format!("event: {kind}\ndata: {of}\n\n"))
}

/// What a watcher asks for.
#[derive(Debug, Deserialize)]
struct Asked {
    /// The tab to show. Absent, the one the agent used last.
    #[serde(default)]
    tab: Option<String>,
}

/// Watch: the tabs, the shown tab's page, and what the agent does, as
/// events, for as long as the watcher listens. Rules 2 to 5.
async fn events(State(state): State<Shared>, Query(asked): Query<Asked>) -> Response {
    let (sent, heard) = mpsc::channel::<Bytes>(8);
    tokio::spawn(async move {
        let (kept, mut done) = state.activity.watched().await;
        if sent.send(event("history", &json!(kept))).await.is_err() {
            return;
        }
        let mut looks = tokio::time::interval(LOOK);
        looks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let (mut told, mut shown_as, mut memory_as) = (Value::Null, String::new(), Value::Null);
        let mut look: u32 = 0;
        loop {
            tokio::select! {
                did = done.recv() => {
                    match did {
                        Ok(did) => {
                            if sent.send(event("did", &did)).await.is_err() {
                                return;
                            }
                        }
                        // What was missed is missed: the next is told.
                        Err(broadcast::error::RecvError::Lagged(_)) => {}
                        Err(broadcast::error::RecvError::Closed) => return,
                    }
                    continue;
                }
                _ = looks.tick() => {}
            }
            // Rule 2: the tabs, where they have changed. They are said before the page, which is of the tab they say is shown.
            let (now, shown) = tabs(&state, asked.tab.as_deref()).await;
            if now != told {
                if sent.send(event("tabs", &now)).await.is_err() {
                    return;
                }
                told = now;
            }
            if look.is_multiple_of(LINE_EVERY) {
                let memory = state.tabs.memory().await;
                if memory != memory_as {
                    if sent.send(event("memory", &memory)).await.is_err() {
                        return;
                    }
                    memory_as = memory;
                } else if sent.send(Bytes::from_static(b": watching\n\n")).await.is_err() {
                    return;
                }
            }
            look = look.wrapping_add(1);
            // Rule 3: the shown tab's page, where it has changed. A page that asks a question shows nothing until it is answered.
            let Some(tab) = shown else {
                shown_as.clear();
                continue;
            };
            if snapshot::blocked(&tab).is_err() {
                continue;
            }
            let Ok(shot) = tab.told("Page.captureScreenshot", json!({ "format": "jpeg", "quality": 60 })).await else { continue };
            let Some(data) = shot.get("data").and_then(Value::as_str) else { continue };
            let as_shown = format!("{}:{data}", tab.id);
            if as_shown != shown_as {
                if sent.send(event("page", &json!({ "tab": tab.id, "image": data }))).await.is_err() {
                    return;
                }
                shown_as = as_shown;
            }
        }
    });
    let stream = futures_util::stream::unfold(heard, |mut heard| async move { heard.recv().await.map(|piece| (Ok::<_, Infallible>(piece), heard)) });
    let mut response = Response::new(Body::from_stream(stream));
    response.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static("text/event-stream"));
    response.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

/// The frontend's routes: every one a `GET`. Rule 1.
pub fn routes() -> Router<Shared> {
    Router::new().route("/frontend", get(|| async { Redirect::permanent("/frontend/") })).route("/frontend/", get(|| async { ([(header::CACHE_CONTROL, "no-store")], Html(PAGE)).into_response() })).route("/frontend/events", get(events))
}

/// Whether `tool` is this tool itself: rule 7.
pub fn own(state: &Shared, tool: &Tool) -> bool {
    state.own.get().is_some_and(|own| matches!(tool, Tool { template, agent: Some((of, index)) } if *template == own.template && *of == own.agent.template && *index == own.agent.index))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arguments(of: Value) -> JsonObject {
        of.as_object().expect("an object").clone()
    }

    #[test]
    fn what_was_typed_is_said_by_its_length() {
        // Rule 4.
        assert_eq!(described("type_text", &arguments(json!({ "tab": "t1", "text": "hunter2", "submit": true })), None), "type_text 7 characters, then Enter");
        assert_eq!(described("fill", &arguments(json!({ "tab": "t1", "ref": "e5", "value": "s" })), None), "fill e5 with 1 character");
        assert_eq!(described("fill_form", &arguments(json!({ "tab": "t1", "fields": [{ "ref": "e5", "value": "abc" }, { "ref": "e6", "value": "secret" }] })), None), "fill_form e5 with 3 characters; e6 with 6 characters");
        assert_eq!(described("handle_dialog", &arguments(json!({ "tab": "t1", "accept": true, "text": "alice" })), None), "handle_dialog accept, with 5 characters");
        for said in [described("type_text", &arguments(json!({ "text": "hunter2" })), None), described("fill", &arguments(json!({ "ref": "e1", "value": "hunter2" })), None)] {
            assert!(!said.contains("hunter2"), "{said}");
        }
    }

    #[test]
    fn what_was_done_is_said() {
        let said = |name: &str, of: Value| described(name, &arguments(of), None);
        assert_eq!(said("open_frontend", json!({ "link": "diverge://tools/55bb/frontend" })), "open_frontend diverge://tools/55bb/frontend");
        assert_eq!(said("click", json!({ "tab": "t1", "ref": "e3", "double": true })), "click e3, twice");
        assert_eq!(said("press_key", json!({ "tab": "t1", "key": "Control+V" })), "press_key Control+V");
        assert_eq!(said("click_at", json!({ "tab": "t1", "x": 480, "y": 62.5, "button": "right", "count": 2 })), "click_at 480,62.5, right, 2 times");
        assert_eq!(said("click_at", json!({ "tab": "t1", "x": 480.0, "y": 62 })), "click_at 480,62");
        assert_eq!(said("drag_at", json!({ "tab": "t1", "from_x": 1, "from_y": 2, "to_x": 3, "to_y": 4 })), "drag_at 1,2 to 3,4");
        assert_eq!(said("scroll_at", json!({ "tab": "t1", "x": 300, "y": 600, "dy": 240 })), "scroll_at 300,600 by 0,240");
        assert_eq!((said("navigate", json!({ "tab": "t1", "path": "/frontend/act" })), said("navigate", json!({ "tab": "t1", "to": "back" }))), ("navigate /frontend/act".to_string(), "navigate back".to_string()));
        assert_eq!((said("wait_for", json!({ "tab": "t1", "text": "Done" })), said("wait_for", json!({ "tab": "t1", "text_gone": "Loading" }))), ("wait_for \"Done\"".to_string(), "wait_for \"Loading\" to go".to_string()));
        assert_eq!((said("zoom", json!({ "tab": "t1", "x0": 0, "y0": 0, "x1": 860, "y1": 200 })), said("take_snapshot", json!({ "tab": "t1" })), said("get_memory", json!({}))), ("zoom 0,0 to 860,200".to_string(), "take_snapshot".to_string(), "get_memory".to_string()));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn a_watcher_who_arrives_as_things_are_done_has_each_once() {
        for _ in 0..200 {
            let activity = Arc::new(Activity::default());
            let doing: Vec<_> = (0..4)
                .map(|_| {
                    let activity = Arc::clone(&activity);
                    tokio::spawn(async move {
                        for _ in 0..10 {
                            activity.done(json!({ "tool": "click" })).await;
                        }
                    })
                })
                .collect();
            tokio::task::yield_now().await;
            let (mut had, mut done) = activity.watched().await;
            for doing in doing {
                doing.await.expect("done");
            }
            while let Ok(did) = done.try_recv() {
                had.push(did);
            }
            assert_eq!(had.iter().map(|did| did["number"].as_u64().expect("a number")).collect::<Vec<_>>(), (1..=40).collect::<Vec<_>>());
        }
    }

    #[tokio::test]
    async fn the_last_things_done_are_kept_and_no_more() {
        // Rule 6.
        let activity = Activity::default();
        for _ in 0..KEPT + 5 {
            activity.done(json!({ "tool": "take_snapshot" })).await;
        }
        let (kept, mut done) = activity.watched().await;
        assert_eq!((kept.len(), kept[0]["number"].clone(), kept[KEPT - 1]["number"].clone()), (KEPT, json!(6), json!(KEPT + 5)));
        activity.done(json!({ "tool": "click" })).await;
        assert_eq!(done.try_recv().expect("told")["number"], json!(KEPT + 6));
    }

    /// The frontend, served for a test: its address.
    async fn served(state: &Shared) -> String {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.expect("a port");
        let address = listener.local_addr().expect("an address").to_string();
        let app = routes().with_state(Arc::clone(state));
        tokio::spawn(async move { axum::serve(listener, app).await });
        address
    }

    #[tokio::test]
    async fn it_is_for_watching_and_for_nothing_else() {
        // Rule 1: a page, and nothing that takes anything.
        let state: Shared = Arc::default();
        let address = served(&state).await;
        let client = reqwest::Client::new();
        let page = client.get(format!("http://{address}/frontend/")).send().await.expect("answered");
        assert_eq!(page.status(), 200);
        let page = page.text().await.expect("a page");
        assert!(page.contains("<title>Frontend</title>") && !page.contains("<form") && !page.contains("method:") && !page.contains("fetch("), "the page sends nothing");
        for path in ["/frontend/", "/frontend/events", "/frontend/click", "/frontend/events?tab=t1"] {
            for method in [reqwest::Method::POST, reqwest::Method::PUT, reqwest::Method::DELETE, reqwest::Method::PATCH] {
                let answered = client.request(method.clone(), format!("http://{address}{path}")).body("{}").send().await.expect("answered").status();
                assert!(answered == 405 || answered == 404, "{method} {path} is {answered}");
            }
        }
    }

    /// A stream of events, and every one it has given.
    struct Watching {
        stream: reqwest::Response,
        held: String,
        seen: Vec<(String, Value)>,
        /// How many of them have been looked at for a `next`.
        looked: usize,
    }

    impl Watching {
        async fn begun(address: &str, path: &str) -> Watching {
            let stream = reqwest::get(format!("http://{address}{path}")).await.expect("watching");
            assert_eq!(stream.headers()["content-type"], "text/event-stream");
            Watching { stream, held: String::new(), seen: Vec::new(), looked: 0 }
        }

        /// Read more of the stream into what was seen.
        async fn more(&mut self) {
            let piece = tokio::time::timeout(Duration::from_secs(20), self.stream.chunk()).await.expect("the stream went quiet").expect("the stream").expect("the stream ended");
            self.held.push_str(&String::from_utf8_lossy(&piece));
            while let Some(end) = self.held.find("\n\n") {
                let one: String = self.held.drain(..end + 2).collect();
                let kind = one.lines().find_map(|line| line.strip_prefix("event: ")).unwrap_or_default().to_string();
                if let Some(data) = one.lines().find_map(|line| line.strip_prefix("data: ")) {
                    self.seen.push((kind, serde_json::from_str(data).expect("JSON")));
                }
            }
        }

        /// The first event `enough` says so of, among every one seen,
        /// read for until there is one: for some seconds at most.
        async fn any(&mut self, of: &str, enough: impl Fn(&str, &Value) -> bool) -> Value {
            let until = tokio::time::Instant::now() + Duration::from_secs(30);
            loop {
                if let Some((_, found)) = self.seen.iter().find(|(kind, event)| enough(kind, event)) {
                    return found.clone();
                }
                assert!(tokio::time::Instant::now() < until, "no event came that is {of}: {:?}", self.seen.iter().map(|(kind, _)| kind.as_str()).collect::<Vec<_>>());
                self.more().await;
            }
        }

        /// The next event `enough` says so of, after those a `next`
        /// has given.
        async fn next(&mut self, of: &str, enough: impl Fn(&str, &Value) -> bool) -> Value {
            let until = tokio::time::Instant::now() + Duration::from_secs(30);
            loop {
                while self.looked < self.seen.len() {
                    let (kind, event) = &self.seen[self.looked];
                    self.looked += 1;
                    if enough(kind, event) {
                        return event.clone();
                    }
                }
                assert!(tokio::time::Instant::now() < until, "no event came next that is {of}");
                self.more().await;
            }
        }
    }

    #[tokio::test]
    async fn a_watcher_sees_the_tabs_the_page_and_what_is_done() {
        use crate::proxy::tests::{named, tool};
        use crate::tabs::tests::handed;
        if !crate::browser::for_tests() {
            return;
        }
        let state = handed(&[(&named(), &tool().await)]);
        let address = served(&state).await;
        // Rule 5: watching starts nothing.
        let mut watching = Watching::begun(&address, "/frontend/events").await;
        assert_eq!(watching.any("the history", |kind, _| kind == "history").await, json!([]));
        let none = watching.any("the tabs", |kind, _| kind == "tabs").await;
        assert_eq!((none["tabs"].clone(), none["shown"].clone(), none["follows"].clone()), (json!([]), Value::Null, json!(true)));
        assert!(state.tabs.all().await.is_empty());
        // Rules 2 to 4: the agent opens a tab, and the watcher is told, and shown its page.
        let call = |name: &'static str, of: Value| {
            let state = Arc::clone(&state);
            async move { crate::mcp::call(&state, name, arguments(of)).await }
        };
        call("open_frontend", json!({ "link": named().link() })).await;
        let opened = watching.any("the opening", |kind, of| kind == "did" && of["tool"] == json!("open_frontend")).await;
        assert_eq!((opened["tab"].clone(), opened["said"].clone(), opened["number"].clone()), (json!("t1"), json!(format!("open_frontend {}", named().link())), json!(1)));
        let one = watching.any("the tab, shown", |kind, of| kind == "tabs" && of["shown"] == json!("t1")).await;
        assert_eq!((one["tabs"][0]["tab"].clone(), one["tabs"][0]["title"].clone(), one["tabs"][0]["link"].clone(), one["last_used"].clone()), (json!("t1"), json!("Fake tool"), json!(named().link()), json!("t1")));
        let page = watching.any("its page", |kind, _| kind == "page").await;
        assert!(page["tab"] == json!("t1") && page["image"].as_str().is_some_and(|image| image.starts_with("/9j/")));
        // Rule 3: a tab is said to be shown before its page is.
        let place = |watching: &Watching, enough: &dyn Fn(&str, &Value) -> bool| watching.seen.iter().position(|(kind, event)| enough(kind, event)).expect("seen");
        assert!(place(&watching, &|kind, of| kind == "tabs" && of["shown"] == json!("t1")) < place(&watching, &|kind, _| kind == "page"));
        // Rule 4: where the pointer was put, and what was typed by its length alone.
        call("click_at", json!({ "tab": "t1", "x": 200, "y": 300, "then": "none" })).await;
        let clicked = watching.any("the click", |kind, of| kind == "did" && of["tool"] == json!("click_at")).await;
        assert_eq!((clicked["said"].clone(), clicked["point"].clone(), clicked["pressed"].clone()), (json!("click_at 200,300"), json!([200.0, 300.0]), json!(true)));
        // A reference is said as what it is of, and its middle is where the pointer goes.
        call("click", json!({ "tab": "t1", "ref": "e2", "then": "none" })).await;
        let by_reference = watching.any("the click by a reference", |kind, of| kind == "did" && of["tool"] == json!("click")).await;
        assert!(by_reference["said"] == json!("click textbox \"Name\"") && by_reference["point"][0].as_f64().is_some_and(|x| x > 0.0), "{by_reference}");
        // What was typed is on the page, so the page is shown again: and it is said by its length.
        while watching.looked < watching.seen.len() {
            watching.looked += 1;
        }
        call("type_text", json!({ "tab": "t1", "text": "hunter2", "then": "none" })).await;
        let typed = watching.any("the typing", |kind, of| kind == "did" && of["tool"] == json!("type_text")).await;
        assert!(typed["said"] == json!("type_text 7 characters") && !typed.to_string().contains("hunter2"), "{typed}");
        watching.next("the page again", |kind, _| kind == "page").await;
        // What is refused is said to have been.
        call("click", json!({ "tab": "t1", "ref": "e99", "then": "none" })).await;
        let refused = watching.any("the refusal", |kind, of| kind == "did" && of["refused"].is_string()).await;
        assert!(refused["refused"].as_str().is_some_and(|why| why.contains("was not in this tab's last snapshot")) && refused.get("point").is_none());
        // Rule 6: a watcher who arrives late is given what was done; and may choose a tab that is not there, which shows the agent's.
        let mut late = Watching::begun(&address, "/frontend/events?tab=t9").await;
        assert_eq!(late.any("the history", |kind, _| kind == "history").await.as_array().map(Vec::len), Some(5));
        let chosen = late.any("the tabs", |kind, _| kind == "tabs").await;
        assert_eq!((chosen["shown"].clone(), chosen["follows"].clone()), (json!("t1"), json!(false)));
        late.any("the page", |kind, of| kind == "page" && of["tab"] == json!("t1")).await;
        // Watching used no tab: the agent's use of it is what is said.
        let used = state.tabs.all().await[0].said().await["last_used"].clone();
        tokio::time::sleep(Duration::from_millis(1500)).await;
        assert_eq!(state.tabs.all().await[0].said().await["last_used"], used);
        // Rule 7.
        assert!(!own(&state, &named()));
        state.tabs.closed("t1").await.expect("closed");
        let closed = watching.next("no tab", |kind, of| kind == "tabs" && of["tabs"] == json!([])).await;
        assert_eq!(closed["shown"], Value::Null);
    }
}
