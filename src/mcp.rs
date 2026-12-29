//! The MCP server at `/mcp`: the tools an agent calls.
//!
//! To add a tool: a parameters type, an entry in [`NAMES`] and in
//! [`all`], and an arm in [`answer`].

use std::sync::Arc;

use rmcp::model::{CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation, JsonObject, ListToolsResult, PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool};
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer, ServerHandler};
use schemars::JsonSchema;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::NAME;
use crate::act;
use crate::page::{self, Asked};
use crate::snapshot::{self, Then};
use crate::state::Shared;
use crate::watch;

/// Every tool's name, in the order they are listed.
pub const NAMES: [&str; 19] = [
    "list_frontends",
    "open_frontend",
    "list_tabs",
    "close_tab",
    "get_memory",
    "take_snapshot",
    "take_screenshot",
    "zoom",
    "click",
    "fill",
    "fill_form",
    "type_text",
    "press_key",
    "click_at",
    "drag_at",
    "scroll_at",
    "navigate",
    "wait_for",
    "handle_dialog",
];

/// What a tool takes that takes nothing.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Nothing {}

/// What `list_frontends` takes.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Listing {
    /// List only what is after this one, by its `link`: the last of
    /// one answer, to have the next page.
    #[serde(default)]
    pub after: Option<String>,
    /// List only what is before this one, by its `link`. Alone, it
    /// asks for the page that ends just before it.
    #[serde(default)]
    pub before: Option<String>,
    /// How many to answer at most. Absent, 50.
    #[serde(default)]
    pub count: Option<u64>,
}

/// What `open_frontend` takes.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Open {
    /// The frontend's Diverge link, as `list_frontends` states one and
    /// as a request carries one:
    /// `diverge://tools/<template>/<agent template>/<agent
    /// index>/frontend`, or `diverge://tools/<template>/frontend`.
    pub link: String,
}

/// What a tool takes that is asked of one tab.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OfTab {
    /// The tab, as `open_frontend` answered it and `list_tabs` states
    /// it: `t1`, `t2`, and so on.
    pub tab: String,
}

/// What `zoom` takes.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Zoom {
    /// The tab.
    pub tab: String,
    /// The left edge of the part, in the screenshot's pixels.
    pub x0: f64,
    /// Its top edge.
    pub y0: f64,
    /// Its right edge, past `x0` by 8 at least.
    pub x1: f64,
    /// Its bottom edge, past `y0` by 8 at least.
    pub y1: f64,
}

/// What `click` takes.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Click {
    /// The tab.
    pub tab: String,
    /// The element's reference, from the tab's last snapshot, as `e3`.
    #[serde(rename = "ref")]
    pub reference: String,
    /// Whether to click twice, as one double click. Absent, once.
    #[serde(default)]
    pub double: Option<bool>,
    /// What to answer of the page after: `snapshot`, `screenshot` or
    /// `none`. Absent, `snapshot`.
    #[serde(default)]
    pub then: Option<Then>,
}

/// One field to fill.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Field {
    /// The field's reference, from the tab's last snapshot.
    #[serde(rename = "ref")]
    pub reference: String,
    /// What it is to hold: text for a text field, an option's text for
    /// a select, `true` or `false` for a checkbox or a radio.
    pub value: String,
}

/// What `fill` takes.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Fill {
    /// The tab.
    pub tab: String,
    /// The field's reference, from the tab's last snapshot.
    #[serde(rename = "ref")]
    pub reference: String,
    /// What it is to hold: text for a text field, an option's text for
    /// a select, `true` or `false` for a checkbox or a radio.
    pub value: String,
    /// What to answer of the page after. Absent, `snapshot`.
    #[serde(default)]
    pub then: Option<Then>,
}

/// What `fill_form` takes.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FillForm {
    /// The tab.
    pub tab: String,
    /// The fields, filled in this order: at least one.
    pub fields: Vec<Field>,
    /// What to answer of the page after. Absent, `snapshot`.
    #[serde(default)]
    pub then: Option<Then>,
}

/// What `type_text` takes.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TypeText {
    /// The tab.
    pub tab: String,
    /// What to type, where the focus is.
    pub text: String,
    /// Whether to press Enter after. Absent, not.
    #[serde(default)]
    pub submit: Option<bool>,
    /// What to answer of the page after. Absent, `snapshot`.
    #[serde(default)]
    pub then: Option<Then>,
}

/// What `press_key` takes.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PressKey {
    /// The tab.
    pub tab: String,
    /// The key, as a browser names it, `Enter`, `Tab`, `Escape`,
    /// `ArrowDown`, `a`; or a chord, its keys joined by `+`, modifiers
    /// first, as `Control+V`.
    pub key: String,
    /// What to answer of the page after. Absent, `snapshot`.
    #[serde(default)]
    pub then: Option<Then>,
}

/// What `click_at` takes.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ClickAt {
    /// The tab.
    pub tab: String,
    /// How far right the point is, in the screenshot's pixels: 0 to
    /// 1279.
    pub x: f64,
    /// How far down it is: 0 to 799.
    pub y: f64,
    /// The button: `left`, `right` or `middle`. Absent, `left`.
    #[serde(default)]
    pub button: Option<String>,
    /// How many clicks, as one: 1, 2 or 3. Absent, 1.
    #[serde(default)]
    pub count: Option<u64>,
    /// What to answer of the page after. Absent, `screenshot`.
    #[serde(default)]
    pub then: Option<Then>,
}

/// What `drag_at` takes.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DragAt {
    /// The tab.
    pub tab: String,
    /// Where the pointer is pressed: how far right.
    pub from_x: f64,
    /// And how far down.
    pub from_y: f64,
    /// Where it is let go: how far right.
    pub to_x: f64,
    /// And how far down.
    pub to_y: f64,
    /// What to answer of the page after. Absent, `screenshot`.
    #[serde(default)]
    pub then: Option<Then>,
}

/// What `scroll_at` takes.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ScrollAt {
    /// The tab.
    pub tab: String,
    /// How far right the point is.
    pub x: f64,
    /// How far down it is.
    pub y: f64,
    /// How far the wheel turns to the right, in pixels; to the left
    /// where it is less than nothing. Absent, not at all.
    #[serde(default)]
    pub dx: Option<f64>,
    /// How far it turns down, in pixels; up where it is less than
    /// nothing. Absent, not at all.
    #[serde(default)]
    pub dy: Option<f64>,
    /// What to answer of the page after. Absent, `screenshot`.
    #[serde(default)]
    pub then: Option<Then>,
}

/// What `navigate` takes.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Navigate {
    /// The tab.
    pub tab: String,
    /// A path of the tab's frontend to go to, beneath `/frontend`, as
    /// `/frontend/settings`. This or `to`.
    #[serde(default)]
    pub path: Option<String>,
    /// `back`, `forward` or `reload`. This or `path`.
    #[serde(default)]
    pub to: Option<String>,
    /// What to answer of the page after. Absent, `snapshot`.
    #[serde(default)]
    pub then: Option<Then>,
}

/// What `wait_for` takes.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WaitFor {
    /// The tab.
    pub tab: String,
    /// What the page is to come to say. This or `text_gone`.
    #[serde(default)]
    pub text: Option<String>,
    /// What the page is to say no longer. This or `text`.
    #[serde(default)]
    pub text_gone: Option<String>,
    /// How long to wait at most, in seconds: 1 to 600. Absent, 30.
    #[serde(default)]
    pub seconds: Option<u64>,
    /// What to answer of the page after. Absent, `snapshot`.
    #[serde(default)]
    pub then: Option<Then>,
}

/// What `handle_dialog` takes.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct HandleDialog {
    /// The tab.
    pub tab: String,
    /// Whether to accept it, as OK does, or to dismiss it, as Cancel
    /// does.
    pub accept: bool,
    /// What to answer a prompt with. Absent, what it offers.
    #[serde(default)]
    pub text: Option<String>,
    /// What to answer of the page after. Absent, `snapshot`.
    #[serde(default)]
    pub then: Option<Then>,
}

/// A tool: its name, what it does, and what it takes.
fn tool<P: JsonSchema>(name: &'static str, description: &str) -> Tool {
    let schema = serde_json::to_value(schemars::schema_for!(P)).ok().and_then(|value| value.as_object().cloned()).unwrap_or_default();
    Tool::new(name, description.to_string(), Arc::new(schema))
}

/// What a call was given, as what its tool takes.
fn parameters<P: DeserializeOwned>(arguments: JsonObject) -> Result<P, String> {
    serde_json::from_value(Value::Object(arguments)).map_err(|error| format!("the parameters are not what this tool takes: {error}"))
}

/// Every tool, as `tools/list` states them.
///
/// A description is what an agent reads to decide whether to call the
/// tool and how: say what it does, what it answers and what it keeps.
pub fn all() -> Vec<Tool> {
    /// What every tool that acts on a page says of its answer.
    const THEN: &str = "After it, the page is left a moment and answered as `then` says: a `snapshot`, a `screenshot`, or `none`. Where the page opens a dialog instead, that is said, and `handle_dialog` answers it.";
    vec![
        tool::<Listing>(
            "list_frontends",
            "The tools whose frontends this agent may open, as `frontends`: each with its `link`, which `open_frontend` takes, the `tool` it names, a `name` and an `image` where the civilization states one, whether it is `deployed` now, and the `tab` open on it, where there is one. A frontend is a tool's own website, made for a person: this tool is how an agent uses one. Whether a tool has a frontend is not known until it is opened. `after` and `before` are a `link`. Answers `more_before` and `more_after`, and `not_listed`, why some could not be listed, where that is so.",
        ),
        tool::<Open>(
            "open_frontend",
            "Open a tab on a tool's frontend, by the frontend's `link`, or answer the tab already open on it: one frontend has one tab. Answers the `tab`, which every other tool here takes, the `link` and `tool` it is connected to, its page's `title` and `path`, and `opened_now`, whether this call opened it; and then a snapshot of the page, as `take_snapshot` answers one. Opening starts the tool behind it where it is stopped. A tab stays open, and may keep that tool running, until `close_tab` closes it: nothing closes it for you. Refused, with why, where the tool is not found, is not this agent's to open, or has no frontend; and where the link is this tool's own, which is for a person to watch your tabs by.",
        ),
        tool::<Nothing>(
            "list_tabs",
            "The open tabs, in the order they were opened, as `tabs`: each with its `tab`, the `link` and `tool` it is connected to, its page's `title` and `path`, when it was `opened` and `last_used`, `holds_connection`, whether its page keeps a connection open, which keeps the tool behind it running, and the `dialog` its page has open, where it asks a question. It takes nothing.",
        ),
        tool::<OfTab>("close_tab", "Close a `tab`. What its page held open is let go, so the tool behind it may stop, and what the page had kept is gone. Answers the tab `closed`, its `link`, and `tabs_left`. With the last tab closed the browser stops, and holds no memory."),
        tool::<Nothing>(
            "get_memory",
            "What memory is in use, in bytes: for each tab its `memory`, for the `browser` what all its processes hold together, and for the `container` what is `used`, the `most_used` it has been, its `limit`, and what is `free`. An ordinary page holds some tens of megabytes, one that shows a remote desktop about a hundred, and the browser itself about three hundred while any tab is open. Use it to tell whether another tab would fit, or which to close. A number that could not be read is null. It takes nothing.",
        ),
        tool::<OfTab>(
            "take_snapshot",
            "A `tab`'s page as text: the way to read a page, and to find what to act on. One line is one thing, indented beneath what holds it: its role, its name, and what is so of it, as `- button \"Save\" [ref=e3]`, and text as `- text: …`. What can be acted on has a `ref`, which `click`, `fill` and the like take; a reference is an element's for as long as the element lasts, and is good only from the last snapshot. A canvas and an image are stated with where they are, `[box=x,y,width,height]`: what is inside one, such as a remote desktop, is not text, and is seen with `take_screenshot` and reached by a point. The first line says the tab, its link, its page's title and path.",
        ),
        tool::<OfTab>(
            "take_screenshot",
            "A `tab`'s page as an image, 1280 by 800 pixels: what a person would see. Use it where a snapshot cannot say what is there, as inside a canvas, which is how a remote desktop is shown. A point's `x` and `y`, which `click_at` and the like take, are this image's pixels, counted from its top left corner.",
        ),
        tool::<Zoom>("zoom", "A part of a `tab`'s page as an image, shown up to four times as large: for what is too small to read in a screenshot. The part is `x0`, `y0`, `x1`, `y1`, in the screenshot's pixels. A point in the answer is not a point of the page: read with it, and point with the screenshot."),
        tool::<Click>("click", &format!("Click an element of a `tab`'s page, by its `ref` from the tab's last snapshot; with `double`, twice as one double click. The element is brought into view and clicked in its middle, as a person would. One that has gone from the page since the snapshot is refused, saying so. {THEN}")),
        tool::<Fill>("fill", &format!("Set a field of a `tab`'s page, by its `ref`, to `value`: what it held is replaced. A text field takes text, a select the text of one of its options, a checkbox or a radio `true` or `false`. A select with no such option is refused, saying what it holds. {THEN}")),
        tool::<FillForm>("fill_form", &format!("Set several fields of a `tab`'s page at once, each a `ref` and a `value`, as `fill` sets one, in the order given. It stops at the first that is refused, saying which, and what was before it stays filled. Prefer it to `fill` for a form. {THEN}")),
        tool::<TypeText>("type_text", &format!("Type `text` in a `tab`, a key at a time, where the focus is: click a field or a point first to put it there. With `submit`, Enter is pressed after. It adds to what a field holds, where `fill` replaces it. It is how text is typed into a canvas, such as a remote desktop. {THEN}")),
        tool::<PressKey>("press_key", &format!("Press a `key` in a `tab`, or a chord: `Enter`, `Tab`, `Escape`, `Backspace`, `Delete`, `ArrowDown`, `Home`, `PageUp`, `F5`, one character, or keys joined by `+` with modifiers first, as `Control+V` or `Control+Shift+ArrowLeft`. The modifiers are `Control`, `Shift`, `Alt` and `Meta`. `Control+A`, `Control+C`, `Control+X`, `Control+V` and `Control+Z` select all, copy, cut, paste and undo, as they do for a person: what one tab's page copied is pasted into another with `Control+V`. {THEN}")),
        tool::<ClickAt>("click_at", &format!("Click a point of a `tab`'s page, `x` and `y` in the screenshot's pixels from its top left corner: for what has no `ref`, as inside a canvas, which is how a remote desktop is shown. `button` is `left`, `right` or `middle`, and `count` 1, 2 or 3 clicks as one. Take a screenshot first to know where to point. {THEN} Absent, `then` is `screenshot`.")),
        tool::<DragAt>("drag_at", &format!("Press the pointer at one point of a `tab`'s page, `from_x` and `from_y`, move it to another, `to_x` and `to_y`, and let go: to drag something, or to select across. Points are in the screenshot's pixels. {THEN} Absent, `then` is `screenshot`.")),
        tool::<ScrollAt>("scroll_at", &format!("Turn the wheel at a point of a `tab`'s page, `x` and `y` in the screenshot's pixels: `dy` pixels down, or up where it is less than nothing, and `dx` to the right. What is under the point is what scrolls. A page that is read by `take_snapshot` needs no scrolling to be read whole. {THEN} Absent, `then` is `screenshot`.")),
        tool::<Navigate>("navigate", &format!("Send a `tab` to another page of the same frontend: a `path` beneath `/frontend`, or `to`, which is `back`, `forward` or `reload`. A tab stays on its frontend: any other address is refused, and another frontend is another tab. It waits for the page to load. {THEN}")),
        tool::<WaitFor>("wait_for", &format!("Wait until a `tab`'s page comes to say `text`, or says `text_gone` no longer, for `seconds` at most: 30 where absent, 600 at most. Use it after something that takes a while. An error where the time runs out first. {THEN}")),
        tool::<HandleDialog>("handle_dialog", &format!("Answer the dialog a `tab`'s page has open: an alert, a confirm or a prompt, which blocks the page until it is answered. `accept` is OK, and not to is Cancel; `text` is what a prompt is answered with. Answers what the dialog was. An error where the page has none open. {THEN}")),
    ]
}

/// What a tool answers: a value, or content, which may hold an image.
pub enum Answered {
    /// A value, sent as structured content.
    Value(Value),
    /// Content, as it is.
    Content(Vec<ContentBlock>),
}

/// `list_frontends`.
async fn frontends(state: &Shared, asked: Asked<'_>) -> Result<Value, String> {
    let whole = state.doors.listed(&state.client, state.own.get()).await?;
    if whole.tools.is_empty() && !whole.trouble.is_empty() {
        return Err(whole.trouble.join("; "));
    }
    // Its own is not for it to open.
    let mut all: Vec<_> = whole.tools.into_iter().filter(|listed| !watch::own(state, &listed.tool)).collect();
    all.sort_by_key(|listed| listed.tool.link());
    // A frontend is named, as a place in the list, by its link.
    let (page, more_before, more_after) = page::cut(all, asked, |sorted, cursor| Ok((sorted.partition_point(|listed| listed.tool.link().as_str() < cursor), sorted.partition_point(|listed| listed.tool.link().as_str() <= cursor))))?;
    let mut items = Vec::with_capacity(page.len());
    for listed in page {
        let mut item = json!({ "link": listed.tool.link(), "tool": listed.tool.said(), "deployed": listed.deployed });
        if let Some(name) = listed.name {
            item["name"] = json!(name);
        }
        if let Some(image) = listed.image {
            item["image"] = json!(image);
        }
        if let Some(tab) = state.tabs.on(&listed.tool).await {
            item["tab"] = json!(tab);
        }
        items.push(item);
    }
    let mut answer = page::answered("frontends", items, more_before, more_after);
    if !whole.trouble.is_empty() {
        answer["not_listed"] = json!(whole.trouble);
    }
    Ok(answer)
}

/// One call, answered or refused with why.
async fn answer(state: &Shared, name: &str, arguments: JsonObject) -> Result<Answered, String> {
    match name {
        "list_frontends" => {
            let Listing { after, before, count } = parameters(arguments)?;
            frontends(state, Asked { after: after.as_deref(), before: before.as_deref(), count }).await.map(Answered::Value)
        }
        "open_frontend" => {
            let Open { link } = parameters(arguments)?;
            if crate::link::Tool::read(&link).is_ok_and(|tool| watch::own(state, &tool)) {
                return Err("that is this tool's own frontend, where a person watches what your tabs show: it is not for you to open".to_string());
            }
            let (tab, opened_now) = state.tabs.opened(state, &link).await?;
            let mut said = tab.said().await;
            said["opened_now"] = json!(opened_now);
            let mut content = vec![ContentBlock::text(said.to_string())];
            content.extend(snapshot::looked(&tab, Then::Snapshot).await);
            Ok(Answered::Content(content))
        }
        "list_tabs" => {
            parameters::<Nothing>(arguments)?;
            Ok(Answered::Value(json!({ "tabs": state.tabs.listed().await })))
        }
        "close_tab" => state.tabs.closed(&parameters::<OfTab>(arguments)?.tab).await.map(Answered::Value),
        "get_memory" => {
            parameters::<Nothing>(arguments)?;
            Ok(Answered::Value(state.tabs.memory().await))
        }
        "take_snapshot" => {
            let tab = state.tabs.tab(&parameters::<OfTab>(arguments)?.tab).await?;
            Ok(Answered::Content(vec![ContentBlock::text(snapshot::snapshot(&tab).await?)]))
        }
        "take_screenshot" => {
            let tab = state.tabs.tab(&parameters::<OfTab>(arguments)?.tab).await?;
            snapshot::screenshot(&tab, None).await.map(Answered::Content)
        }
        "zoom" => {
            let Zoom { tab, x0, y0, x1, y1 } = parameters(arguments)?;
            let tab = state.tabs.tab(&tab).await?;
            snapshot::screenshot(&tab, Some([x0, y0, x1, y1])).await.map(Answered::Content)
        }
        "click" => {
            let Click { tab, reference, double, then } = parameters(arguments)?;
            let tab = state.tabs.tab(&tab).await?;
            act::click(&tab, &reference, double.unwrap_or(false)).await?;
            Ok(Answered::Content(act::after(&tab, then.unwrap_or_default()).await))
        }
        "fill" => {
            let Fill { tab, reference, value, then } = parameters(arguments)?;
            let tab = state.tabs.tab(&tab).await?;
            act::fill(&tab, &reference, &value).await?;
            Ok(Answered::Content(act::after(&tab, then.unwrap_or_default()).await))
        }
        "fill_form" => {
            let FillForm { tab, fields, then } = parameters(arguments)?;
            if fields.is_empty() {
                return Err("`fields` names no field".to_string());
            }
            let tab = state.tabs.tab(&tab).await?;
            for (place, field) in fields.iter().enumerate() {
                act::fill(&tab, &field.reference, &field.value).await.map_err(|why| format!("field {} of {}, `{}`, was not filled: {why}. The {place} before it were", place + 1, fields.len(), field.reference))?;
            }
            Ok(Answered::Content(act::after(&tab, then.unwrap_or_default()).await))
        }
        "type_text" => {
            let TypeText { tab, text, submit, then } = parameters(arguments)?;
            let tab = state.tabs.tab(&tab).await?;
            act::type_text(&tab, &text, submit.unwrap_or(false)).await?;
            Ok(Answered::Content(act::after(&tab, then.unwrap_or_default()).await))
        }
        "press_key" => {
            let PressKey { tab, key, then } = parameters(arguments)?;
            let tab = state.tabs.tab(&tab).await?;
            act::press_key(&tab, &key).await?;
            Ok(Answered::Content(act::after(&tab, then.unwrap_or_default()).await))
        }
        "click_at" => {
            let ClickAt { tab, x, y, button, count, then } = parameters(arguments)?;
            let tab = state.tabs.tab(&tab).await?;
            act::click_at(&tab, x, y, button.as_deref(), count).await?;
            Ok(Answered::Content(act::after(&tab, then.unwrap_or(Then::Screenshot)).await))
        }
        "drag_at" => {
            let DragAt { tab, from_x, from_y, to_x, to_y, then } = parameters(arguments)?;
            let tab = state.tabs.tab(&tab).await?;
            act::drag_at(&tab, (from_x, from_y), (to_x, to_y)).await?;
            Ok(Answered::Content(act::after(&tab, then.unwrap_or(Then::Screenshot)).await))
        }
        "scroll_at" => {
            let ScrollAt { tab, x, y, dx, dy, then } = parameters(arguments)?;
            let tab = state.tabs.tab(&tab).await?;
            act::scroll_at(&tab, x, y, dx.unwrap_or(0.0), dy.unwrap_or(0.0)).await?;
            Ok(Answered::Content(act::after(&tab, then.unwrap_or(Then::Screenshot)).await))
        }
        "navigate" => {
            let Navigate { tab, path, to, then } = parameters(arguments)?;
            let tab = state.tabs.tab(&tab).await?;
            act::navigate(&tab, path.as_deref(), to.as_deref()).await?;
            Ok(Answered::Content(act::after(&tab, then.unwrap_or_default()).await))
        }
        "wait_for" => {
            let WaitFor { tab, text, text_gone, seconds, then } = parameters(arguments)?;
            let tab = state.tabs.tab(&tab).await?;
            let (text, gone) = match (text, text_gone) {
                (Some(text), None) => (text, false),
                (None, Some(text)) => (text, true),
                _ => return Err("give `text`, what the page is to say, or `text_gone`, what it is to say no longer: one of them".to_string()),
            };
            act::wait_for(&tab, &text, gone, seconds).await?;
            Ok(Answered::Content(snapshot::looked(&tab, then.unwrap_or_default()).await))
        }
        "handle_dialog" => {
            let HandleDialog { tab, accept, text, then } = parameters(arguments)?;
            let tab = state.tabs.tab(&tab).await?;
            let answered = act::handle_dialog(&tab, accept, text.as_deref()).await?;
            let mut content = vec![ContentBlock::text(answered.to_string())];
            content.extend(act::after(&tab, then.unwrap_or_default()).await);
            Ok(Answered::Content(content))
        }
        _ => Err(format!("there is no tool named {name}")),
    }
}

/// One call, as its result: what the tool answered, or its error.
pub async fn call(state: &Shared, name: &str, arguments: JsonObject) -> CallToolResult {
    // Whoever watches is told of it, as it ends.
    let watched = watch::before(state, name, &arguments).await;
    let answered = answer(state, name, arguments).await;
    watch::after(state, watched, answered.as_ref().err().map(String::as_str)).await;
    match answered {
        Ok(Answered::Value(value)) => CallToolResult::structured(value),
        Ok(Answered::Content(content)) => CallToolResult::success(content),
        Err(why) => CallToolResult::error(vec![ContentBlock::text(why)]),
    }
}

/// The MCP server: the state it serves the tools from.
#[derive(Clone)]
pub struct Server(pub Shared);

impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build()).with_server_info(Implementation::new(NAME, env!("CARGO_PKG_VERSION")))
    }

    async fn list_tools(&self, _request: Option<PaginatedRequestParams>, _context: RequestContext<RoleServer>) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(all()))
    }

    async fn call_tool(&self, request: CallToolRequestParams, _context: RequestContext<RoleServer>) -> Result<CallToolResponse, ErrorData> {
        if !NAMES.contains(&request.name.as_ref()) {
            return Err(ErrorData::invalid_params(format!("there is no tool named {}", request.name), None));
        }
        Ok(CallToolResponse::from(call(&self.0, &request.name, request.arguments.clone().unwrap_or_default()).await))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_is_a_tool_and_no_description_breaks_a_line() {
        let all = all();
        assert_eq!(all.iter().map(|tool| tool.name.as_ref()).collect::<Vec<_>>(), NAMES);
        for tool in &all {
            let description = tool.description.as_deref().unwrap_or_default();
            assert!(!description.is_empty() && !description.contains('\n') && !description.contains("  "), "{}", tool.name);
        }
    }
}
