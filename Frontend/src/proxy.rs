//! A tab's proxy: the one thing the tab's browser can reach, which
//! reaches one tool's frontend and nothing else.
//!
//! A tab's browser is told to send everything through this proxy, what
//! is for the loopback included. So whatever a page asks for arrives
//! here, and here it is the tab's own frontend, or it is refused.
//!
//! The rules:
//!
//! 1. **One proxy is one tab's**, on a loopback port of its own. The
//!    tab's pages are at `http://127.0.0.1:<port>/frontend/…`, which a
//!    browser takes to be as safe as a page of the machine's own.
//! 2. **Only that address is reached.** A request for any other host,
//!    any other port, or any other scheme is refused: the open
//!    internet, another tab's frontend, and whatever else listens in
//!    the container, the daemon's connection among it.
//! 3. **Only what is beneath `/frontend` is the tool's.** Beside it,
//!    the two files of Diverge's theme are answered here, as the
//!    viewer answers them. Anything else is not found.
//! 4. **A request is made again of the tool**, through its
//!    [`door`](crate::door): the same method, path and body, and the
//!    same headers but for those that are one connection's own.
//! 5. **A WebSocket is carried** for as long as it is open. While one
//!    is, the tab holds a connection open, and so holds the tool
//!    behind it up.
//! 6. **What the door refuses is an answer**: the tool not found, not
//!    this tool's to open, or with no frontend, each said in words.
//! 7. **A proxy that is stopped ends everything it carries.**

use std::convert::Infallible;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use bytes::Bytes;
use diverge_sdk::shared::containers::frontend::request::Head;
use futures_util::StreamExt as _;
use http_body_util::combinators::UnsyncBoxBody;
use http_body_util::{BodyExt, Full, StreamBody};
use hyper::body::Incoming;
use hyper::header::{HeaderName, HeaderValue};
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _};
use tokio::sync::watch;

use crate::door::{Answers, Frame, Writer};
use crate::link::Tool;
use crate::state::Shared;

/// Diverge's theme, as the viewer serves it to a frontend: rule 3.
const THEME_CSS: &str = include_str!("theme/theme.css");
const THEME_JS: &str = include_str!("theme/theme.js");

/// The headers that are one connection's own, and are not carried:
/// rule 4.
const HOP: [&str; 10] = ["connection", "keep-alive", "transfer-encoding", "te", "trailer", "upgrade", "proxy-connection", "proxy-authenticate", "proxy-authorization", "host"];

/// What the proxy answers with.
type Answer = Response<UnsyncBoxBody<Bytes, std::io::Error>>;

/// What one proxy serves from.
struct Served {
    state: Shared,
    tool: Tool,
    /// The address it is at: `127.0.0.1:<port>`.
    address: String,
    /// How many WebSockets it carries now: rule 5.
    open: Arc<AtomicUsize>,
    /// What the door last refused, in words: rule 6.
    refused: Arc<Mutex<Option<String>>>,
    /// Told when it is stopped: rule 7.
    stopped: watch::Receiver<bool>,
}

/// A tab's proxy, running.
pub struct Proxy {
    /// Its loopback port.
    pub port: u16,
    /// How many WebSockets it carries now.
    pub open: Arc<AtomicUsize>,
    refused: Arc<Mutex<Option<String>>>,
    stop: watch::Sender<bool>,
}

impl Proxy {
    /// Start a proxy for `tool`: rule 1.
    pub async fn started(state: Shared, tool: Tool) -> Result<Proxy, String> {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.map_err(|error| format!("no port could be bound for the tab: {error}"))?;
        let port = listener.local_addr().map_err(|error| error.to_string())?.port();
        let (stop, stopped) = watch::channel(false);
        let open = Arc::new(AtomicUsize::new(0));
        let refused = Arc::new(Mutex::new(None));
        let served = Arc::new(Served { state, tool, address: format!("127.0.0.1:{port}"), open: Arc::clone(&open), refused: Arc::clone(&refused), stopped });
        tokio::spawn(async move {
            let mut ended = served.stopped.clone();
            loop {
                let accepted = tokio::select! {
                    accepted = listener.accept() => accepted,
                    _ = ended.wait_for(|stopped| *stopped) => break,
                };
                let Ok((connection, _)) = accepted else { continue };
                tokio::spawn(connected(Arc::clone(&served), TokioIo::new(connection)));
            }
        });
        Ok(Proxy { port, open, refused, stop })
    }

    /// Where the tab's pages are: rule 1.
    pub fn origin(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    /// What the door last refused, where it refused anything: that
    /// the tool is not found, not this tool's to open, or has no
    /// frontend. Rule 6.
    pub fn refused(&self) -> Option<String> {
        self.refused.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Stop it: rule 7.
    pub fn stopped(&self) {
        self.stop.send_replace(true);
    }
}

impl Drop for Proxy {
    fn drop(&mut self) {
        self.stopped();
    }
}

/// One connection to the proxy, served to its end, or to the proxy's.
async fn connected<I>(served: Arc<Served>, connection: I)
where
    I: hyper::rt::Read + hyper::rt::Write + Unpin + Send + 'static,
{
    let mut ended = served.stopped.clone();
    let service = service_fn(move |request| asked(Arc::clone(&served), request));
    let serving = hyper::server::conn::http1::Builder::new().serve_connection(connection, service).with_upgrades();
    tokio::select! {
        _ = serving => {}
        _ = ended.wait_for(|stopped| *stopped) => {}
    }
}

/// An answer of words.
fn said(status: StatusCode, words: &str) -> Answer {
    let mut answer = Response::new(BodyExt::boxed_unsync(Full::new(Bytes::copy_from_slice(words.as_bytes())).map_err(|never: Infallible| match never {})));
    *answer.status_mut() = status;
    answer.headers_mut().insert("content-type", HeaderValue::from_static("text/plain; charset=utf-8"));
    answer
}

/// One request of the proxy, as a future of a named type: a tunnel is
/// served by what serves any connection, which asks this again.
fn asked(served: Arc<Served>, request: Request<Incoming>) -> Pin<Box<dyn Future<Output = Result<Answer, Infallible>> + Send>> {
    Box::pin(answered(served, request))
}

/// One request of the proxy: rules 2 and 3.
async fn answered(served: Arc<Served>, request: Request<Incoming>) -> Result<Answer, Infallible> {
    // A tunnel is asked for by its address, and is carried only to the
    // tab's own: rule 2. What comes through it is served as any
    // request is.
    if request.method() == Method::CONNECT {
        if request.uri().authority().map(|authority| authority.as_str()) != Some(served.address.as_str()) {
            return Ok(said(StatusCode::FORBIDDEN, "this tab reaches its own frontend, and nothing else"));
        }
        tokio::spawn(async move {
            if let Ok(tunnel) = hyper::upgrade::on(request).await {
                connected(served, tunnel).await;
            }
        });
        return Ok(Response::new(BodyExt::boxed_unsync(Full::new(Bytes::new()).map_err(|never: Infallible| match never {}))));
    }
    // Rule 2: by the address asked for, which is in the request's line
    // where a browser asks its proxy, and in its `Host` in a tunnel.
    let host = match request.uri().authority() {
        Some(authority) => Some(authority.as_str().to_string()),
        None => request.headers().get("host").and_then(|host| host.to_str().ok()).map(str::to_string),
    };
    let plain = request.uri().scheme_str().is_none_or(|scheme| scheme == "http");
    if !plain || host.as_deref() != Some(served.address.as_str()) {
        return Ok(said(StatusCode::FORBIDDEN, "this tab reaches its own frontend, and nothing else"));
    }
    // Rule 3.
    let path = request.uri().path_and_query().map_or_else(|| "/".to_string(), |path| path.as_str().to_string());
    let theme = match request.uri().path() {
        "/diverge/theme.css" => Some((THEME_CSS, "text/css; charset=utf-8")),
        "/diverge/theme.js" => Some((THEME_JS, "text/javascript; charset=utf-8")),
        _ => None,
    };
    if let Some((file, kind)) = theme {
        if request.method() != Method::GET && request.method() != Method::HEAD {
            return Ok(said(StatusCode::METHOD_NOT_ALLOWED, "the theme is read, and nothing else"));
        }
        let mut answer = said(StatusCode::OK, if request.method() == Method::HEAD { "" } else { file });
        answer.headers_mut().insert("content-type", HeaderValue::from_static(kind));
        answer.headers_mut().insert("cache-control", HeaderValue::from_static("no-cache"));
        return Ok(answer);
    }
    let head = Head { method: request.method().to_string(), path, headers: Vec::new() };
    if !head.reachable() {
        return Ok(said(StatusCode::NOT_FOUND, "only what is beneath /frontend is a tool's frontend"));
    }
    Ok(carried(&served, request, head).await)
}

/// The headers of `all` that are carried on: rule 4. On a request
/// that switches the protocol, `Connection` and `Upgrade` are too.
fn kept<'a>(all: impl Iterator<Item = (&'a str, &'a str)>, upgrade: bool) -> Vec<(String, String)> {
    all.filter(|(name, _)| {
        let name = name.to_ascii_lowercase();
        !HOP.contains(&name.as_str()) || (upgrade && (name == "connection" || name == "upgrade"))
    })
    .map(|(name, value)| (name.to_string(), value.to_string()))
    .collect()
}

/// A request, made again of the tool, and its answer: rules 4 to 6.
async fn carried(served: &Arc<Served>, mut request: Request<Incoming>, mut head: Head) -> Answer {
    let upgrade = request.headers().contains_key("upgrade");
    head.headers = kept(request.headers().iter().filter_map(|(name, value)| value.to_str().ok().map(|value| (name.as_str(), value))), upgrade);
    let bodied = request.headers().contains_key("content-length") || request.headers().contains_key("transfer-encoding");
    let (mut answers, writer) = match served.state.doors.open(&served.state.client, &served.tool, head).await {
        Ok(opened) => opened,
        Err(why) => {
            *served.refused.lock().unwrap_or_else(PoisonError::into_inner) = Some(why.clone());
            return said(StatusCode::BAD_GATEWAY, &why);
        }
    };
    // What the browser is to be switched to, taken before the request
    // is given away: rule 5.
    let switching = upgrade.then(|| hyper::upgrade::on(&mut request));
    let writer = Arc::new(writer);
    if !upgrade {
        // Rule 4: the body, a piece at a time, each once the last is taken.
        let (writer, mut body, mut ended) = (Arc::clone(&writer), request.into_body(), served.stopped.clone());
        tokio::spawn(async move {
            if bodied {
                loop {
                    let piece = tokio::select! {
                        piece = body.frame() => piece,
                        _ = ended.wait_for(|stopped| *stopped) => return,
                    };
                    match piece {
                        Some(Ok(piece)) => {
                            if let Ok(bytes) = piece.into_data()
                                && !writer.body(&bytes).await
                            {
                                return;
                            }
                        }
                        Some(Err(_)) => return writer.cancel().await,
                        None => break,
                    }
                }
            }
            writer.end().await;
        });
    }
    // Rule 6.
    let refusal = |status: StatusCode, why: &str| {
        *served.refused.lock().unwrap_or_else(PoisonError::into_inner) = Some(why.to_string());
        said(status, why)
    };
    let (status, headers) = match answers.next().await {
        Some(Frame::Head { status, headers }) => (status, headers),
        Some(Frame::NotFound) => return refusal(StatusCode::NOT_FOUND, "the tool was not found"),
        Some(Frame::Forbidden) => return refusal(StatusCode::FORBIDDEN, "this Frontend may not open that tool's frontend: its template's reach does not cover it"),
        Some(Frame::NoFrontend) => return refusal(StatusCode::NOT_FOUND, "the tool's image declares no frontend"),
        Some(Frame::Error(why)) => return refusal(StatusCode::BAD_GATEWAY, &format!("the tool's frontend could not be reached: {why}")),
        Some(Frame::Body(_)) | None => return refusal(StatusCode::BAD_GATEWAY, "the tool's frontend did not answer"),
    };
    let switched = upgrade && status == 101;
    let mut answer = Response::new(BodyExt::boxed_unsync(http_body_util::Empty::new().map_err(|never: Infallible| match never {})));
    *answer.status_mut() = StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY);
    for (name, value) in kept(headers.iter().map(|(name, value)| (name.as_str(), value.as_str())), switched) {
        if let (Ok(name), Ok(value)) = (HeaderName::from_bytes(name.as_bytes()), HeaderValue::from_str(&value)) {
            answer.headers_mut().append(name, value);
        }
    }
    match (switched, switching) {
        // Rule 5.
        (true, Some(switching)) => {
            let (open, ended) = (Arc::clone(&served.open), served.stopped.clone());
            tokio::spawn(async move {
                if let Ok(browser) = switching.await {
                    open.fetch_add(1, Ordering::SeqCst);
                    piped(TokioIo::new(browser), answers, &writer, ended).await;
                    open.fetch_sub(1, Ordering::SeqCst);
                }
                writer.cancel().await;
            });
        }
        // Asked to switch, and answered otherwise: an ordinary answer,
        // to a request that had no body.
        (_, switching) => {
            if switching.is_some() {
                writer.end().await;
            }
            let ended = served.stopped.clone();
            let pieces = futures_util::stream::unfold((answers, ended, writer), |(mut answers, mut ended, writer)| async move {
                let piece = tokio::select! {
                    piece = answers.next() => piece,
                    _ = ended.wait_for(|stopped| *stopped) => None,
                };
                match piece {
                    Some(Frame::Body(bytes)) => Some((Ok(hyper::body::Frame::data(bytes)), (answers, ended, writer))),
                    Some(Frame::Error(why)) => Some((Err(std::io::Error::other(why)), (answers, ended, writer))),
                    _ => None,
                }
            });
            *answer.body_mut() = BodyExt::boxed_unsync(StreamBody::new(pieces));
        }
    }
    answer
}

/// A WebSocket, carried both ways until either side ends, or the
/// proxy does: rules 5 and 7.
async fn piped<I>(browser: I, mut answers: Answers, writer: &Writer, mut ended: watch::Receiver<bool>)
where
    I: AsyncRead + AsyncWrite + Unpin,
{
    let (mut from_browser, mut to_browser) = tokio::io::split(browser);
    let down = async {
        while let Some(Frame::Body(bytes)) = answers.next().await {
            if to_browser.write_all(&bytes).await.is_err() {
                break;
            }
        }
    };
    let up = async {
        let mut buffer = vec![0u8; 64 * 1024];
        loop {
            match from_browser.read(&mut buffer).await {
                Ok(0) | Err(_) => break,
                Ok(read) => {
                    if !writer.body(&buffer[..read]).await {
                        break;
                    }
                }
            }
        }
    };
    tokio::select! {
        () = down => {}
        () = up => {}
        _ = ended.wait_for(|stopped| *stopped) => {}
    }
}

#[cfg(test)]
pub mod tests {
    use std::time::Duration;

    use axum::extract::ws::{Message, WebSocketUpgrade};
    use axum::http::HeaderMap;
    use axum::response::Html;
    use futures_util::SinkExt as _;
    use serde_json::{Value, json};
    use tokio::net::TcpStream;

    use super::*;
    use crate::door::Doors;
    use crate::state::State;

    /// A page that says what is done to it: its fields, a pad that
    /// states each press, key and turn of the wheel, a dialog, and
    /// something that comes late.
    const ACT: &str = r#"<!doctype html><title>Act</title><body style="margin:0">
<h1>Act</h1>
<input id="who" aria-label="Name" value="old">
<textarea id="notes" aria-label="Notes"></textarea>
<select id="color" aria-label="Color"><option>Red</option><option disabled>Grey</option><option>Green</option><option value="b">Blue sky</option></select>
<label><input type="checkbox" id="agree"> Agree</label>
<button id="save">Save</button> <button id="ask">Ask</button> <button id="later">Later</button> <button id="clear">Clear</button>
<a href="/frontend/">Home</a> <a href="/frontend/" target="_blank">Elsewhere</a> <button id="window">Window</button>
<p id="out"></p>
<div id="pad" tabindex="0" style="position:absolute;left:0;top:400px;width:1280px;height:400px;background:#ccd"></div>
<script>
const at = id => document.getElementById(id);
const say = text => { at('out').textContent += '[' + text + ']'; };
let changed = 0, moved = 0;
at('color').onchange = () => { changed++; };
at('save').onclick = () => say('saved ' + at('who').value + '/' + at('notes').value + '/' + at('color').value + '/' + at('agree').checked + '/' + changed);
at('save').ondblclick = () => say('twice');
at('ask').onclick = () => { say('confirm ' + confirm('Sure?')); say('prompt ' + prompt('Who?', 'nobody')); };
at('later').onclick = () => setTimeout(() => say('arrived'), 900);
at('clear').onclick = () => { at('out').textContent = ''; };
at('window').onclick = () => { window.open('/frontend/'); say('window asked for'); };
at('pad').onmousedown = event => say('down ' + event.clientX + ',' + event.clientY + ' ' + event.button + ' ' + event.detail);
at('pad').onmousemove = event => { if (event.buttons) moved++; };
at('pad').onmouseup = event => say('up ' + event.clientX + ',' + event.clientY + ' ' + (moved > 5));
at('pad').onwheel = event => say('wheel ' + event.deltaX + ',' + event.deltaY);
at('pad').onkeydown = event => say('key ' + (event.ctrlKey ? 'C-' : '') + (event.shiftKey ? 'S-' : '') + event.key + ' ' + event.code);
at('pad').oncontextmenu = event => event.preventDefault();
</script>"#;

    /// A page of text, as pages write it: in pieces, some of them
    /// marked, in blocks and in lines.
    const TEXT: &str = r#"<!doctype html><title>Text</title>
<p>Paste <b>this</b>, exactly, and <i>Save</i>.</p>
<div>One</div><div>Two</div>
<ul><li><b>Sign in</b> to the console.</li><li>Then <a href="/frontend/">go home</a> now.</li></ul>
<span>three</span><span>four</span><br>five
<pre>code here</pre>
<label>Key <input value="abc"></label>
<table><tr><th>Name</th><th>Size</th></tr><tr><td>a.txt</td><td>12</td></tr></table>"#;

    /// A tool's program, for a test: a frontend beneath `/frontend`,
    /// and something beside it that is none of a frontend's. Answers
    /// the address it is at.
    pub async fn tool() -> String {
        let app = axum::Router::new()
            .route("/frontend/", axum::routing::get(|| async { Html("<!doctype html><title>Fake tool</title><h1>hello</h1><button id=\"go\">Go</button><input id=\"name\" aria-label=\"Name\">") }))
            .route("/frontend/act", axum::routing::get(|| async { Html(ACT) }))
            .route("/frontend/text", axum::routing::get(|| async { Html(TEXT) }))
            .route("/frontend/echo", axum::routing::post(|body: Bytes| async move { body }))
            .route("/frontend/headers", axum::routing::get(|headers: HeaderMap| async move { axum::Json(headers.iter().map(|(name, value)| (name.to_string(), json!(value.to_str().unwrap_or_default()))).collect::<serde_json::Map<String, Value>>()) }))
            .route(
                "/frontend/ws",
                axum::routing::get(|upgrade: WebSocketUpgrade| async move {
                    upgrade.on_upgrade(|mut socket| async move {
                        while let Some(Ok(message)) = socket.recv().await {
                            if let Message::Text(text) = message
                                && socket.send(Message::Text(format!("echo {text}").into())).await.is_err()
                            {
                                break;
                            }
                        }
                    })
                }),
            )
            .route("/secret", axum::routing::get(|| async { "what is not beneath /frontend" }));
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.expect("a port");
        let address = listener.local_addr().expect("an address").to_string();
        tokio::spawn(async move { axum::serve(listener, app).await });
        address
    }

    /// A tool of one agent, as a link names one.
    pub fn named() -> Tool {
        Tool::Dependency { template: "77aa".to_string(), agent: Some(("9f2c".to_string(), 0)) }
    }

    /// A proxy for [`named`], whose door is `address`.
    async fn proxied(address: &str) -> Proxy {
        let state = Arc::new(State { doors: Doors::by_hand(&[(&named(), address)]), ..State::default() });
        Proxy::started(state, named()).await.expect("a proxy")
    }

    /// A browser's part: every request through the proxy.
    fn browser(proxy: &Proxy) -> reqwest::Client {
        reqwest::Client::builder().proxy(reqwest::Proxy::http(proxy.origin()).expect("a proxy")).build().expect("a client")
    }

    /// Wait for `what` to hold, looking often, for a few seconds at most.
    async fn until(what: impl Fn() -> bool, of: &str) {
        for _ in 0..400 {
            if what() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("it never came to be that {of}");
    }

    /// A tunnel through the proxy to `authority`: the connection, and
    /// the status the proxy answered.
    async fn tunnel(proxy: &Proxy, authority: &str) -> (TcpStream, String) {
        let mut stream = TcpStream::connect(("127.0.0.1", proxy.port)).await.expect("the proxy");
        stream.write_all(format!("CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\n\r\n").as_bytes()).await.expect("sent");
        let mut answered = Vec::new();
        while !answered.ends_with(b"\r\n\r\n") {
            let mut byte = [0u8; 1];
            if stream.read(&mut byte).await.expect("read") == 0 {
                break;
            }
            answered.push(byte[0]);
        }
        let status = String::from_utf8_lossy(&answered).lines().next().unwrap_or_default().to_string();
        (stream, status)
    }

    #[tokio::test]
    async fn a_tabs_requests_are_made_again_of_its_tool() {
        let address = tool().await;
        let proxy = proxied(&address).await;
        let browser = browser(&proxy);
        let at = proxy.origin();
        // Rule 4: a page.
        let page = browser.get(format!("{at}/frontend/")).send().await.expect("answered");
        assert_eq!((page.status().as_u16(), page.headers().get("content-type").and_then(|kind| kind.to_str().ok()).map(str::to_string)), (200, Some("text/html; charset=utf-8".to_string())));
        assert!(page.text().await.expect("a page").contains("<h1>hello</h1>"));
        // A body, larger than one piece.
        let sent = "abc".repeat(100_000);
        let echoed = browser.post(format!("{at}/frontend/echo")).body(sent.clone()).send().await.expect("answered").text().await.expect("a body");
        assert_eq!(echoed, sent);
        // Its headers, but for those that are a connection's own.
        let carried: Value = serde_json::from_str(&browser.get(format!("{at}/frontend/headers?x=1")).header("x-asked", "yes").header("proxy-authorization", "Basic secret").send().await.expect("answered").text().await.expect("JSON")).expect("JSON");
        assert_eq!((carried["x-asked"].clone(), carried.get("proxy-authorization"), carried.get("proxy-connection"), carried["host"].clone()), (json!("yes"), None, None, json!(address)));
    }

    #[tokio::test]
    async fn only_the_tabs_own_frontend_is_reached() {
        let address = tool().await;
        let proxy = proxied(&address).await;
        let browser = browser(&proxy);
        let at = proxy.origin();
        // Rule 2: another port of the loopback, the tool's own address, and the open internet.
        for elsewhere in ["http://127.0.0.1:80/daemon".to_string(), format!("http://{address}/frontend/"), "http://example.com/".to_string(), "http://localhost/frontend/".to_string()] {
            let refused = browser.get(&elsewhere).send().await.expect("answered");
            assert_eq!(refused.status().as_u16(), 403, "{elsewhere}");
            assert!(refused.text().await.expect("why").contains("nothing else"));
        }
        // A tunnel to anywhere else is not made.
        for authority in ["127.0.0.1:80", "example.com:443", address.as_str()] {
            assert!(tunnel(&proxy, authority).await.1.contains("403"), "{authority}");
        }
        // Rule 3: what is not beneath /frontend is not the tool's, though the tool has it.
        for outside in ["/secret", "/", "/frontendx", "/frontend/../secret", "/favicon.ico"] {
            assert_eq!(browser.get(format!("{at}{outside}")).send().await.expect("answered").status().as_u16(), 404, "{outside}");
        }
        // The theme is answered here, and only read.
        let theme = browser.get(format!("{at}/diverge/theme.css")).send().await.expect("answered");
        assert_eq!((theme.status().as_u16(), theme.headers().get("content-type").and_then(|kind| kind.to_str().ok()).map(str::to_string)), (200, Some("text/css; charset=utf-8".to_string())));
        assert_eq!(theme.text().await.expect("the theme"), THEME_CSS);
        assert_eq!(browser.get(format!("{at}/diverge/theme.js")).send().await.expect("answered").text().await.expect("the theme"), THEME_JS);
        assert_eq!(browser.post(format!("{at}/diverge/theme.js")).send().await.expect("answered").status().as_u16(), 405);
        // Rule 6: a tool no door leads to is not found.
        let state = Arc::new(State { doors: Doors::by_hand(&[(&Tool::Standalone { template: "66cc".to_string(), index: 0 }, &address)]), ..State::default() });
        let other = Proxy::started(state, named()).await.expect("a proxy");
        let missing = super::tests::browser(&other).get(format!("{}/frontend/", other.origin())).send().await.expect("answered");
        assert_eq!((missing.status().as_u16(), missing.text().await.expect("why")), (404, "the tool was not found".to_string()));
        assert_eq!((other.refused().as_deref(), proxy.refused()), (Some("the tool was not found"), None));
    }

    #[tokio::test]
    async fn a_websocket_is_carried_and_counted_while_it_is_open() {
        let address = tool().await;
        let proxy = proxied(&address).await;
        // Rule 5: through a tunnel to the tab's own address, as a browser's is.
        let (stream, status) = tunnel(&proxy, &format!("127.0.0.1:{}", proxy.port)).await;
        assert!(status.contains("200"), "{status}");
        let (mut socket, answered) = tokio_tungstenite::client_async(format!("ws://127.0.0.1:{}/frontend/ws", proxy.port), stream).await.expect("a websocket");
        assert_eq!(answered.status().as_u16(), 101);
        for said in ["one", "two"] {
            socket.send(tokio_tungstenite::tungstenite::Message::text(said)).await.expect("sent");
            assert_eq!(socket.next().await.expect("an answer").expect("a message").into_text().expect("text").as_str(), format!("echo {said}"));
        }
        let open = Arc::clone(&proxy.open);
        until(|| open.load(Ordering::SeqCst) == 1, "the tab holds a connection open").await;
        // Closed, it holds none.
        drop(socket);
        until(|| open.load(Ordering::SeqCst) == 0, "the tab holds no connection").await;
        // Rule 7: a proxy that is stopped ends what it carries, and takes nothing more.
        let (stream, _) = tunnel(&proxy, &format!("127.0.0.1:{}", proxy.port)).await;
        let (mut socket, _) = tokio_tungstenite::client_async(format!("ws://127.0.0.1:{}/frontend/ws", proxy.port), stream).await.expect("a websocket");
        until(|| open.load(Ordering::SeqCst) == 1, "the tab holds a connection open").await;
        proxy.stopped();
        until(|| open.load(Ordering::SeqCst) == 0, "the stopped proxy carries nothing").await;
        assert!(!matches!(socket.next().await, Some(Ok(message)) if message.is_text()));
    }
}
