//! Seeing a page: as text, with a reference for each thing that can be
//! acted on, and as an image.
//!
//! The rules:
//!
//! 1. **A snapshot is the page as the browser describes it to
//!    assistive technology**: its accessibility tree, which is what
//!    the page means, and not its markup. Nothing is run in the page
//!    to have it.
//! 2. **One line is one thing**, indented beneath what holds it: its
//!    role, its name in quotes, and what is so of it, as `- button
//!    "Save" [ref=e3]`. Text is `- text: …`, a line for what reads as
//!    one, however many pieces the page wrote it in. What only groups
//!    other things, and has no name, is not a line.
//! 3. **What can be acted on has a reference**, `e1`, `e2`, and so on:
//!    a button, a link, a field, a choice. So has a canvas and an
//!    image, which are stated with where they are, `[box=x,y,width,
//!    height]`, since what is in one can be reached only by a point.
//! 4. **A reference is an element's for as long as it lasts.** The
//!    same element has the same reference in every snapshot of the
//!    tab, and a reference is never given to another.
//! 5. **A reference is good only from the last snapshot.** One that
//!    was not in it is refused, and so is one whose element has gone:
//!    the page has changed, and a new snapshot says how.
//! 6. **A screenshot is the page as it is shown**, [`SIZE`] pixels,
//!    which are what a point's `x` and `y` are counted in, from the
//!    top left.
//! 7. **A zoom is a part of that**, shown larger: for what is too
//!    small to read.
//! 8. **A page that asks a question shows nothing else** until it is
//!    answered: see [`tabs`](crate::tabs).

use std::collections::HashMap;

use rmcp::model::ContentBlock;
use serde_json::{Value, json};

use crate::tabs::{SIZE, Tab};

/// The most of a snapshot that is answered, in characters. A page of
/// more is cut there, and says so.
const MOST: usize = 60_000;

/// The roles that can be acted on: rule 3.
const ACTED_ON: [&str; 20] = ["button", "link", "textbox", "searchbox", "combobox", "listbox", "option", "checkbox", "radio", "switch", "slider", "spinbutton", "menuitem", "menuitemcheckbox", "menuitemradio", "tab", "treeitem", "ColorWell", "DisclosureTriangle", "PopUpButton"];

/// The roles that are stated with where they are: rule 3.
const PLACED: [&str; 3] = ["Canvas", "image", "Video"];

/// The roles that only group, and are a line only where they are
/// named: rule 2.
const GROUPING: [&str; 16] = ["none", "generic", "RootWebArea", "paragraph", "group", "Section", "LayoutTable", "LayoutTableRow", "LayoutTableCell", "LabelText", "Legend", "Iframe", "IframePresentational", "Pre", "Ignored", "presentation"];

/// The roles that are never a line: a part of a line of text.
const WITHIN_TEXT: [&str; 2] = ["InlineTextBox", "LineBreak"];

/// The roles that are text: a piece of it, and what marks an item of
/// a list.
const TEXT: [&str; 2] = ["StaticText", "ListMarker"];

/// The references of a tab: rules 4 and 5.
#[derive(Debug, Default)]
pub struct References {
    /// Each element that was ever given one, by the browser's own
    /// number for it.
    known: HashMap<i64, u64>,
    /// How many were ever given.
    given: u64,
    /// Those of the last snapshot, by reference: the element, and
    /// what it is, as its line says.
    last: HashMap<String, (i64, String)>,
}

impl References {
    /// What `reference` is of, as its line of the last snapshot says:
    /// its role and its name.
    pub fn label(&self, reference: &str) -> Option<String> {
        self.last.get(reference).map(|(_, label)| label.clone())
    }

    /// The reference of the element `node`: rule 4.
    fn of(&mut self, node: i64) -> String {
        let number = match self.known.get(&node) {
            Some(number) => *number,
            None => {
                self.given += 1;
                self.known.insert(node, self.given);
                self.given
            }
        };
        format!("e{number}")
    }

    /// The element `reference` is, where the last snapshot had it:
    /// rule 5.
    pub fn element(&self, reference: &str) -> Result<i64, String> {
        self.last.get(reference).map(|(element, _)| *element).ok_or_else(|| match self.last.is_empty() {
            true => format!("`{reference}` is no reference of this tab's: `take_snapshot` states them"),
            false => format!("`{reference}` was not in this tab's last snapshot, so the page has changed or it never was one: `take_snapshot` states the references there are now"),
        })
    }
}

/// A node's value of the kind the tree states: its `value`.
fn stated<'a>(node: &'a Value, member: &str) -> Option<&'a Value> {
    node.get(member).and_then(|stated| stated.get("value"))
}

/// A node's text of that kind, where it has any.
fn text<'a>(node: &'a Value, member: &str) -> Option<&'a str> {
    stated(node, member).and_then(Value::as_str).filter(|text| !text.is_empty())
}

/// A node's property of that name.
fn property<'a>(node: &'a Value, name: &str) -> Option<&'a Value> {
    node.get("properties")?.as_array()?.iter().find(|property| property.get("name").and_then(Value::as_str) == Some(name)).and_then(|property| stated(property, "value"))
}

/// Text, as one line in quotes.
fn quoted(text: &str) -> String {
    let line: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    format!("\"{}\"", line.replace('\\', "\\\\").replace('"', "\\\""))
}

/// A tree, as it is being written: rules 2 to 4.
struct Writing<'a> {
    by_id: HashMap<&'a str, &'a Value>,
    children: HashMap<&'a str, Vec<&'a str>>,
    boxes: &'a HashMap<i64, [i64; 4]>,
    references: &'a mut References,
    /// The references given in this writing.
    last: HashMap<String, (i64, String)>,
    out: String,
}

impl Writing<'_> {
    /// The text beneath a node, as one line.
    fn beneath(&self, id: &str, into: &mut String) {
        let Some(node) = self.by_id.get(id) else { return };
        if text(node, "role") == Some("StaticText") {
            if let Some(said) = text(node, "name") {
                into.push_str(said);
            }
            return;
        }
        for child in self.children.get(id).into_iter().flatten() {
            self.beneath(child, into);
        }
    }

    /// What is beneath a node, each at `depth`. The pieces of text
    /// that follow one another there are one line, as they read: a
    /// page writes a sentence in pieces wherever a part of it is
    /// marked. A line break ends the line.
    fn within(&mut self, id: &str, depth: usize) {
        let mut reads = String::new();
        for child in self.children.get(id).cloned().unwrap_or_default() {
            let node = self.by_id.get(child).copied();
            let role = node.and_then(|node| text(node, "role")).unwrap_or("none");
            let ignored = node.is_some_and(|node| node.get("ignored").and_then(Value::as_bool) == Some(true));
            if !ignored && TEXT.contains(&role) {
                reads.push_str(node.and_then(|node| stated(node, "name")).and_then(Value::as_str).unwrap_or_default());
                continue;
            }
            self.read(&mut reads, depth);
            if role != "LineBreak" {
                self.line(child, depth);
            }
        }
        self.read(&mut reads, depth);
    }

    /// A line of text, written where there is any, and begun again.
    fn read(&mut self, reads: &mut String, depth: usize) {
        let line = reads.split_whitespace().collect::<Vec<_>>().join(" ");
        if !line.is_empty() {
            self.out.push_str(&format!("{}- text: {line}\n", "  ".repeat(depth)));
        }
        reads.clear();
    }

    /// One node, and what is beneath it, at `depth`.
    fn line(&mut self, id: &str, depth: usize) {
        let Some(node) = self.by_id.get(id).copied() else { return };
        let role = text(node, "role").unwrap_or("none");
        // Text is written by what holds it: see `within`.
        if WITHIN_TEXT.contains(&role) || TEXT.contains(&role) {
            return;
        }
        let ignored = node.get("ignored").and_then(Value::as_bool).unwrap_or(false);
        let name = text(node, "name");
        // Rule 2: what only groups is not a line, and what is beneath it is where it would be.
        let said = !ignored && role != "RootWebArea" && !(GROUPING.contains(&role) && name.is_none());
        if !said {
            return self.within(id, depth);
        }
        let mut written = format!("{}- {}", "  ".repeat(depth), role.to_lowercase());
        if let Some(name) = name {
            written.push(' ');
            written.push_str(&quoted(name));
        }
        let value = stated(node, "value").filter(|value| !value.is_null()).map(|value| value.as_str().map_or_else(|| value.to_string(), str::to_string)).filter(|value| !value.is_empty());
        if let Some(value) = value.as_deref().filter(|value| Some(*value) != name) {
            written.push_str(&format!(" value={}", quoted(value)));
        }
        if let Some(level) = property(node, "level").and_then(Value::as_i64).filter(|_| role == "heading") {
            written.push_str(&format!(" [level={level}]"));
        }
        for so in ["disabled", "focused", "required", "readonly", "multiline"] {
            if property(node, so).and_then(Value::as_bool) == Some(true) {
                written.push_str(&format!(" [{so}]"));
            }
        }
        match property(node, "checked").and_then(Value::as_str) {
            Some("true") => written.push_str(" [checked]"),
            Some("mixed") => written.push_str(" [checked=mixed]"),
            _ => {}
        }
        match property(node, "expanded").and_then(Value::as_bool) {
            Some(true) => written.push_str(" [expanded]"),
            Some(false) => written.push_str(" [collapsed]"),
            None => {}
        }
        // Rule 3.
        let element = node.get("backendDOMNodeId").and_then(Value::as_i64);
        if let Some(element) = element.filter(|_| ACTED_ON.contains(&role) || PLACED.contains(&role)) {
            let reference = self.references.of(element);
            written.push_str(&format!(" [ref={reference}]"));
            let label = match name {
                Some(name) => format!("{} {}", role.to_lowercase(), quoted(name)),
                None => role.to_lowercase(),
            };
            self.last.insert(reference, (element, label));
            if let Some([x, y, width, height]) = self.boxes.get(&element) {
                written.push_str(&format!(" [box={x},{y},{width},{height}]"));
            }
        }
        self.out.push_str(&written);
        self.out.push('\n');
        // What is named by its own text says that text once, and so does a field that holds it.
        let mut held = String::new();
        self.beneath(id, &mut held);
        let same = |a: &str, b: &str| a.split_whitespace().collect::<String>() == b.split_whitespace().collect::<String>();
        if name.is_some_and(|name| same(name, &held)) || value.as_deref().is_some_and(|value| same(value, &held)) {
            return;
        }
        self.within(id, depth + 1);
    }
}

/// The tree, written: rules 2 to 4. `nodes` is the browser's list of
/// them, and `boxes` where each placed element is. The references it
/// gives are then the tab's last.
fn written(nodes: &[Value], boxes: &HashMap<i64, [i64; 4]>, references: &mut References) -> String {
    let by_id: HashMap<&str, &Value> = nodes.iter().filter_map(|node| Some((node.get("nodeId")?.as_str()?, node))).collect();
    let mut children: HashMap<&str, Vec<&str>> = HashMap::new();
    let mut root = None;
    for node in nodes {
        let Some(id) = node.get("nodeId").and_then(Value::as_str) else { continue };
        if node.get("parentId").is_none() && root.is_none() {
            root = Some(id);
        }
        children.insert(id, node.get("childIds").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect());
    }
    let mut writing = Writing { by_id, children, boxes, references, last: HashMap::new(), out: String::new() };
    if let Some(root) = root {
        writing.line(root, 0);
    }
    let Writing { last, mut out, .. } = writing;
    references.last = last;
    if out.chars().count() > MOST {
        out = out.chars().take(MOST).collect();
        out.push_str("\n… the page says more than is answered at once: what is past here is cut\n");
    }
    out
}

/// What a tab that asks a question is refused with: rule 8.
pub fn blocked(tab: &Tab) -> Result<(), String> {
    match tab.asks() {
        Some(dialog) => Err(format!("the tab's page has a dialog open, and does nothing else until it is answered: {}. `handle_dialog` answers it", dialog.said())),
        None => Ok(()),
    }
}

/// Where the element `element` of a tab is: its box, as `x`, `y`,
/// `width` and `height`. Nothing where it is not laid out.
async fn placed(tab: &Tab, element: i64) -> Option<[i64; 4]> {
    let model = tab.told("DOM.getBoxModel", json!({ "backendNodeId": element })).await.ok()?;
    let border = model.pointer("/model/border")?.as_array()?;
    let at = |place: usize| border.get(place).and_then(Value::as_f64);
    let (left, top, right, bottom) = (at(0)?, at(1)?, at(4)?, at(5)?);
    #[expect(clippy::cast_possible_truncation, reason = "a page's pixels are small numbers")]
    let whole = |number: f64| number.round() as i64;
    Some([whole(left), whole(top), whole(right - left), whole(bottom - top)])
}

/// What heads everything said of a tab's page: the tab, what it is
/// connected to, and where its page is.
pub async fn heading(tab: &Tab) -> String {
    let (title, path) = tab.at().await;
    format!("tab {} · {} · {} · {}", tab.id, tab.tool.link(), quoted(&title), path)
}

/// A snapshot of a tab's page: rules 1 to 5, and 8.
pub async fn snapshot(tab: &Tab) -> Result<String, String> {
    blocked(tab)?;
    let tree = tab.told("Accessibility.getFullAXTree", json!({})).await?;
    let nodes: &[Value] = tree.get("nodes").and_then(Value::as_array).map_or(&[], Vec::as_slice);
    // Rule 3: where each canvas and image is.
    let mut boxes = HashMap::new();
    for node in nodes {
        if let (Some(role), Some(element)) = (text(node, "role"), node.get("backendDOMNodeId").and_then(Value::as_i64))
            && PLACED.contains(&role)
            && node.get("ignored").and_then(Value::as_bool) != Some(true)
            && let Some(at) = placed(tab, element).await
        {
            boxes.insert(element, at);
        }
    }
    let written = {
        let mut references = tab.references.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        written(nodes, &boxes, &mut references)
    };
    let heading = heading(tab).await;
    Ok(match written.is_empty() {
        true => format!("{heading}\n(the page says nothing: it is empty, or is still loading)\n"),
        false => format!("{heading}\n{written}"),
    })
}

/// What a tab's page says, as text and nothing else: every piece of
/// its text and every name, each on a line. No reference is given by
/// it, and none is changed.
pub async fn says(tab: &Tab) -> Result<String, String> {
    blocked(tab)?;
    let tree = tab.told("Accessibility.getFullAXTree", json!({})).await?;
    let mut said = String::new();
    for node in tree.get("nodes").and_then(Value::as_array).into_iter().flatten() {
        if node.get("ignored").and_then(Value::as_bool) == Some(true) || text(node, "role").is_some_and(|role| WITHIN_TEXT.contains(&role)) {
            continue;
        }
        for member in ["name", "value"] {
            if let Some(piece) = stated(node, member).and_then(Value::as_str).filter(|piece| !piece.trim().is_empty()) {
                said.push_str(&piece.split_whitespace().collect::<Vec<_>>().join(" "));
                said.push('\n');
            }
        }
    }
    Ok(said)
}

/// A screenshot of a tab's page: rules 6 and 8. With `part`, that part
/// of it, as `x0`, `y0`, `x1`, `y1`, shown larger: rule 7.
pub async fn screenshot(tab: &Tab, part: Option<[f64; 4]>) -> Result<Vec<ContentBlock>, String> {
    blocked(tab)?;
    let (width, height) = (f64::from(SIZE.0), f64::from(SIZE.1));
    let (asked, said, kind) = match part {
        None => (json!({ "format": "jpeg", "quality": 80 }), format!("the page, {} by {} pixels", SIZE.0, SIZE.1), "image/jpeg"),
        Some([x0, y0, x1, y1]) => {
            if !(x0 >= 0.0 && y0 >= 0.0 && x1 <= width && y1 <= height && x1 - x0 >= 8.0 && y1 - y0 >= 8.0) {
                return Err(format!("a part of the page is `x0`, `y0`, `x1`, `y1`, within {} by {}, with `x1` past `x0` and `y1` past `y0` by 8 at least", SIZE.0, SIZE.1));
            }
            // As large as fits the page's own size, and four times at most.
            let scale = (width / (x1 - x0)).min(height / (y1 - y0)).clamp(1.0, 4.0);
            (
                json!({ "format": "png", "clip": { "x": x0, "y": y0, "width": x1 - x0, "height": y1 - y0, "scale": scale } }),
                format!("the part of the page from {x0},{y0} to {x1},{y1}, shown {scale:.1} times as large: a point in it is not a point of the page"),
                "image/png",
            )
        }
    };
    let shot = tab.told("Page.captureScreenshot", asked).await?;
    let Some(data) = shot.get("data").and_then(Value::as_str) else { return Err("the browser gave no image of the page".to_string()) };
    Ok(vec![ContentBlock::text(format!("{}\n{said}", heading(tab).await)), ContentBlock::image(data, kind)])
}

/// What a tool answers with after it has acted, as it was asked to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Then {
    /// A snapshot of the page as it is now.
    #[default]
    Snapshot,
    /// A screenshot of the page as it is now.
    Screenshot,
    /// Nothing of the page.
    None,
}

/// The page, looked at as `then` says. A page that asks a question is
/// said to: rule 8.
pub async fn looked(tab: &Tab, then: Then) -> Vec<ContentBlock> {
    // What the page tried that a tab does not do, said once.
    let mut looked = match tab.windows.swap(0, std::sync::atomic::Ordering::SeqCst) {
        0 => Vec::new(),
        _ => vec![ContentBlock::text("the page tried to open another window, by a link or by itself: a tab is one page, so none was opened, and the tab is where it was".to_string())],
    };
    if let Some(dialog) = tab.asks() {
        looked.push(ContentBlock::text(format!("{}\nthe page opened a dialog, and does nothing else until it is answered: {}. `handle_dialog` answers it", heading(tab).await, dialog.said())));
        return looked;
    }
    looked.extend(match then {
        Then::Snapshot => vec![ContentBlock::text(snapshot(tab).await.unwrap_or_else(|why| format!("the page could not be read: {why}")))],
        Then::Screenshot => screenshot(tab, None).await.unwrap_or_else(|why| vec![ContentBlock::text(format!("the page could not be shown: {why}"))]),
        Then::None => vec![ContentBlock::text(heading(tab).await)],
    });
    looked
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A node of a tree, as the browser states one.
    fn node(id: &str, parent: Option<&str>, role: &str, name: Option<&str>, element: Option<i64>, children: &[&str]) -> Value {
        let mut node = json!({ "nodeId": id, "ignored": false, "role": { "type": "role", "value": role }, "childIds": children });
        if let Some(parent) = parent {
            node["parentId"] = json!(parent);
        }
        if let Some(name) = name {
            node["name"] = json!({ "type": "computedString", "value": name });
        }
        if let Some(element) = element {
            node["backendDOMNodeId"] = json!(element);
        }
        node
    }

    #[test]
    fn a_tree_is_written_a_line_a_thing_with_references() {
        let mut heading = node("2", Some("1"), "heading", Some("Sign in"), Some(10), &["3"]);
        heading["properties"] = json!([{ "name": "level", "value": { "type": "integer", "value": 1 } }]);
        let mut field = node("6", Some("5"), "textbox", Some("Name"), Some(13), &[]);
        field["value"] = json!({ "type": "string", "value": "alice" });
        field["properties"] = json!([{ "name": "focused", "value": { "type": "booleanOrUndefined", "value": true } }]);
        let mut hidden = node("9", Some("1"), "button", Some("Hidden"), Some(15), &[]);
        hidden["ignored"] = json!(true);
        let nodes = vec![
            node("1", None, "RootWebArea", Some("A page"), Some(1), &["2", "4", "5", "8", "9", "10"]),
            heading,
            node("3", Some("2"), "StaticText", Some("Sign in"), Some(11), &["3a"]),
            node("3a", Some("3"), "InlineTextBox", Some("Sign in"), None, &[]),
            node("4", Some("1"), "paragraph", None, Some(12), &["4a"]),
            node("4a", Some("4"), "StaticText", Some("Paste  the\nkey here."), Some(20), &[]),
            node("5", Some("1"), "generic", None, Some(21), &["6", "7"]),
            field,
            node("7", Some("5"), "button", Some("Done"), Some(14), &["7a"]),
            node("7a", Some("7"), "StaticText", Some("Done"), Some(22), &[]),
            node("8", Some("1"), "Canvas", None, Some(16), &[]),
            hidden,
            node("10", Some("1"), "link", Some("Help"), Some(17), &["10a"]),
            node("10a", Some("10"), "StaticText", Some("opens the help"), Some(23), &[]),
        ];
        let mut references = References::default();
        let boxes = HashMap::from([(16, [0, 40, 1280, 760])]);
        // Rules 2 and 3.
        assert_eq!(
            written(&nodes, &boxes, &mut references),
            "- heading \"Sign in\" [level=1]\n- text: Paste the key here.\n- textbox \"Name\" value=\"alice\" [focused] [ref=e1]\n- button \"Done\" [ref=e2]\n- canvas [ref=e3] [box=0,40,1280,760]\n- link \"Help\" [ref=e4]\n  - text: opens the help\n"
        );
        assert_eq!((references.element("e2"), references.element("e3")), (Ok(14), Ok(16)));
        // Rule 4: written again with one gone and one new, each keeps its own, and none is given again.
        let after: Vec<Value> = nodes.iter().filter(|node| node["nodeId"] != json!("7") && node["nodeId"] != json!("7a")).cloned().chain([node("11", Some("1"), "button", Some("Again"), Some(30), &[])]).collect();
        let mut root = after[0].clone();
        root["childIds"] = json!(["2", "4", "5", "8", "9", "10", "11"]);
        let after: Vec<Value> = std::iter::once(root).chain(after.into_iter().skip(1)).collect();
        let again = written(&after, &boxes, &mut references);
        assert!(again.contains("- textbox \"Name\" value=\"alice\" [focused] [ref=e1]") && again.contains("- button \"Again\" [ref=e5]") && !again.contains("Done"), "{again}");
        // Rule 5: the one that is gone is good no longer, and what never was is none.
        assert!(references.element("e2").expect_err("gone").contains("was not in this tab's last snapshot"));
        assert!(references.element("e9").is_err() && references.element("e1").is_ok());
        assert!(References::default().element("e1").expect_err("none").contains("is no reference of this tab's"));
    }

    #[tokio::test]
    async fn a_real_page_is_read_and_shown() {
        use crate::proxy::tests::{named, tool};
        use crate::tabs::tests::handed;
        if !crate::browser::for_tests() {
            return;
        }
        let address = tool().await;
        let state = handed(&[(&named(), &address)]);
        let (tab, _) = state.tabs.opened(&state, &named().link()).await.expect("opened");
        // Rules 1 to 3: the page as it means, each thing a line, what can be acted on with a reference.
        let read = snapshot(&tab).await.expect("a snapshot");
        assert_eq!(read, "tab t1 · diverge://dependency-tools/77aa/9f2c/0/frontend · \"Fake tool\" · /frontend/\n- heading \"hello\" [level=1]\n- button \"Go\" [ref=e1]\n- textbox \"Name\" [ref=e2]\n");
        // Rule 4: read again, each has the reference it had.
        assert_eq!(snapshot(&tab).await.expect("a snapshot"), read);
        // Rule 6: the page as an image, with what it is of said beside it.
        let shown = screenshot(&tab, None).await.expect("a screenshot");
        let sent = serde_json::to_value(&shown).expect("JSON");
        assert!(sent[0]["text"].as_str().expect("text").ends_with("the page, 1280 by 800 pixels"));
        assert_eq!((sent[1]["type"].clone(), sent[1]["mimeType"].clone()), (json!("image"), json!("image/jpeg")));
        assert!(sent[1]["data"].as_str().expect("an image").starts_with("/9j/"));
        // Rule 7: a part of it, larger, and a part that is none refused.
        let part = serde_json::to_value(screenshot(&tab, Some([0.0, 0.0, 320.0, 200.0])).await.expect("a part")).expect("JSON");
        assert!(part[0]["text"].as_str().expect("text").contains("shown 4.0 times as large") && part[1]["data"].as_str().expect("an image").starts_with("iVBOR"));
        for none in [[0.0, 0.0, 4.0, 200.0], [300.0, 0.0, 200.0, 100.0], [0.0, 0.0, 2000.0, 100.0]] {
            assert!(screenshot(&tab, Some(none)).await.is_err(), "{none:?}");
        }
        // As a tool answers after it has acted.
        assert_eq!(serde_json::to_value(looked(&tab, Then::None).await).expect("JSON")[0]["text"], json!(heading(&tab).await));
        assert_eq!(serde_json::to_value(looked(&tab, Then::Snapshot).await).expect("JSON")[0]["text"], json!(read));
        state.tabs.closed("t1").await.expect("closed");
    }

    #[tokio::test]
    async fn text_is_written_as_it_reads() {
        use crate::proxy::tests::{named, tool};
        use crate::tabs::tests::handed;
        if !crate::browser::for_tests() {
            return;
        }
        let address = tool().await;
        let state = handed(&[(&named(), &address)]);
        let (tab, _) = state.tabs.opened(&state, &named().link()).await.expect("opened");
        crate::act::navigate(&tab, Some("/frontend/text"), None).await.expect("sent");
        // Rule 2: a sentence written in pieces is a line, a block is its own, a field's value is said once.
        let expected = [
            "tab t1 · diverge://dependency-tools/77aa/9f2c/0/frontend · \"Text\" · /frontend/text",
            "- text: Paste this, exactly, and Save.",
            "- text: One",
            "- text: Two",
            "- list",
            "  - listitem",
            "    - text: • Sign in to the console.",
            "  - listitem",
            "    - text: • Then",
            "    - link \"go home\" [ref=e1]",
            "    - text: now.",
            "- text: threefour",
            "- text: five",
            "- text: code here",
            "- text: Key",
            "- textbox \"Key\" value=\"abc\" [ref=e2]",
            "- table",
            "  - row",
            "    - columnheader \"Name\"",
            "    - columnheader \"Size\"",
            "  - row",
            "    - cell \"a.txt\"",
            "    - cell \"12\"",
            "",
        ];
        assert_eq!(snapshot(&tab).await.expect("a snapshot"), expected.join("\n"));
        state.tabs.closed("t1").await.expect("closed");
    }

}
