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
use crate::page::{self, Asked};
use crate::snapshot::{self, Then};
use crate::state::Shared;

/// Every tool's name, in the order they are listed.
pub const NAMES: [&str; 8] = ["list_frontends", "open_frontend", "list_tabs", "close_tab", "get_memory", "take_snapshot", "take_screenshot", "zoom"];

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
    /// `diverge://dependency-tools/<template>/<agent
    /// template>/<agent index>/frontend`,
    /// `diverge://dependency-tools/<template>/frontend`, or
    /// `diverge://standalone-tools/<template>/<index>/frontend`.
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
    vec![
        tool::<Listing>(
            "list_frontends",
            "The tools whose frontends this agent may open, as `frontends`: each with its `link`, which `open_frontend` takes, the `tool` it names, a `name` and an `image` where the daemon states one, whether it is `deployed` now, and the `tab` open on it, where there is one. A frontend is a tool's own website, made for a person: this tool is how an agent uses one. Whether a tool has a frontend is not known until it is opened. `after` and `before` are a `link`. Answers `more_before` and `more_after`.",
        ),
        tool::<Open>(
            "open_frontend",
            "Open a tab on a tool's frontend, by the frontend's `link`, or answer the tab already open on it: one frontend has one tab. Answers the `tab`, which every other tool here takes, the `link` and `tool` it is connected to, its page's `title` and `path`, and `opened_now`, whether this call opened it; and then a snapshot of the page, as `take_snapshot` answers one. Opening starts the tool behind it where it is stopped. A tab stays open, and may keep that tool running, until `close_tab` closes it: nothing closes it for you. Refused, with why, where the tool is not found, is not this agent's to open, or has no frontend.",
        ),
        tool::<Nothing>(
            "list_tabs",
            "The open tabs, in the order they were opened, as `tabs`: each with its `tab`, the `link` and `tool` it is connected to, its page's `title` and `path`, when it was `opened` and `last_used`, `holds_connection`, whether its page keeps a connection open, which keeps the tool behind it running, and the `dialog` its page has open, where it asks a question. It takes nothing.",
        ),
        tool::<OfTab>("close_tab", "Close a `tab`. What its page held open is let go, so the tool behind it may stop, and what the page had kept is gone. Answers the tab `closed`, its `link`, and `tabs_left`. With the last tab closed the browser stops, and holds no memory."),
        tool::<Nothing>(
            "get_memory",
            "What memory is in use, in bytes: for each tab its `memory`, for the `browser` what all its processes hold together, and for the `container` what is `used`, the `most_used` it has been, its `limit`, and what is `free`. A tab on a page that shows a remote desktop holds a few hundred megabytes. Use it to tell whether another tab would fit, or which to close. A number that could not be read is null. It takes nothing.",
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
    let mut all = state.doors.listed(&state.client).await?;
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
    Ok(page::answered("frontends", items, more_before, more_after))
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
        _ => Err(format!("there is no tool named {name}")),
    }
}

/// One call, as its result: what the tool answered, or its error.
pub async fn call(state: &Shared, name: &str, arguments: JsonObject) -> CallToolResult {
    match answer(state, name, arguments).await {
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
