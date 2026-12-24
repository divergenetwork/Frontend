//! Acting on a page: by a reference, by a point, and by the keyboard.
//!
//! The rules:
//!
//! 1. **What is done is real input.** A click is the pointer moved,
//!    pressed and let go; a key is a key pressed and let go; text is
//!    typed a key at a time. A page cannot tell it from a person's,
//!    and nothing is run in the page to do it.
//! 2. **An element is acted on by its reference**, from the tab's last
//!    snapshot. It is scrolled into view first, and clicked in its
//!    middle. One that has gone from the page is refused, saying so.
//! 3. **What has no reference is acted on by a point**, in the
//!    screenshot's pixels: what is inside a canvas, such as a remote
//!    desktop.
//! 4. **A field is filled whole**: what it held is replaced. A select
//!    is set to the option that is the value, and a checkbox or a
//!    radio to `true` or `false`. A select that has no such option is
//!    refused, saying what it holds.
//! 5. **A key is named as a browser names it**: `Enter`, `Tab`,
//!    `ArrowDown`, `a`. A chord is its keys joined by `+`, modifiers
//!    first, as `Control+V`. A chord that is a browser's own, to
//!    select all, copy, cut, paste, undo or redo, does that, as it
//!    does under a person's hands.
//! 6. **A page is left a moment to answer** before it is looked at
//!    again: what an action sets off is seldom done at once.
//! 7. **A page that opens a dialog stops there.** Whatever was being
//!    done ends, and the dialog is what is answered: see
//!    [`tabs`](crate::tabs).
//! 8. **A tab stays on its frontend.** It is sent only to a path
//!    beneath `/frontend`, and back and forward only among the pages
//!    it has been at.

use std::time::Duration;

use serde_json::{Value, json};
use tokio::time::Instant;

use crate::snapshot;
use crate::tabs::{SIZE, Tab};

/// How long a page is left to answer an action: rule 6.
const SETTLE: Duration = Duration::from_millis(400);

/// How long a page is given to load after it is sent somewhere.
const LOAD: Duration = Duration::from_secs(30);

/// How long `wait_for` waits where it is not told, in seconds, and
/// the longest it may be told to.
pub const WAIT: (u64, u64) = (30, 600);

/// The modifier keys, as the browser counts them in an event.
const ALT: u64 = 1;
const CONTROL: u64 = 2;
const META: u64 = 4;
const SHIFT: u64 = 8;

/// Ask the browser one thing of a tab, unless its page opens a dialog
/// first: rule 7. Nothing where it did, and the thing asked is left
/// to end by itself.
async fn told(tab: &Tab, method: &str, params: Value) -> Result<Option<Value>, String> {
    let asked = async {
        loop {
            if tab.asks().is_some() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
    };
    tokio::select! {
        answered = tab.told(method, params) => answered.map(Some),
        () = asked => Ok(None),
    }
}

/// What is said of an element that has gone: rule 2.
fn gone(reference: &str, why: &str) -> String {
    format!("`{reference}` is no longer on the page, which has changed since the last snapshot ({why}): `take_snapshot` states what is there now")
}

/// The element a reference is, and the middle of where it is, once it
/// is in view: rule 2.
async fn element(tab: &Tab, reference: &str) -> Result<(i64, f64, f64), String> {
    let element = tab.references.lock().unwrap_or_else(std::sync::PoisonError::into_inner).element(reference)?;
    tab.told("DOM.scrollIntoViewIfNeeded", json!({ "backendNodeId": element })).await.map_err(|why| gone(reference, &why))?;
    let quads = tab.told("DOM.getContentQuads", json!({ "backendNodeId": element })).await.map_err(|why| gone(reference, &why))?;
    let Some(quad) = quads.pointer("/quads/0").and_then(Value::as_array).filter(|quad| quad.len() == 8) else {
        return Err(format!("`{reference}` is on the page and is not shown, so it cannot be clicked: it has no size, or is hidden"));
    };
    let at = |place: usize| quad[place].as_f64().unwrap_or_default();
    Ok((element, (at(0) + at(2) + at(4) + at(6)) / 4.0, (at(1) + at(3) + at(5) + at(7)) / 4.0))
}

/// The pointer, put at a point of a tab's page: what whoever watches
/// is shown.
fn put(tab: &Tab, x: f64, y: f64) {
    *tab.pointer.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some((x, y));
}

/// A point of the page, or why it is none: rule 3.
fn point(x: f64, y: f64) -> Result<(f64, f64), String> {
    if x.is_finite() && y.is_finite() && x >= 0.0 && y >= 0.0 && x < f64::from(SIZE.0) && y < f64::from(SIZE.1) {
        return Ok((x, y));
    }
    Err(format!("a point is `x` from 0 to {} and `y` from 0 to {}, in the screenshot's pixels, and {x},{y} is outside the page", SIZE.0 - 1, SIZE.1 - 1))
}

/// A button of the pointer: its name, and its bit among those held.
fn button(named: Option<&str>) -> Result<(&'static str, u64), String> {
    match named.unwrap_or("left") {
        "left" => Ok(("left", 1)),
        "right" => Ok(("right", 2)),
        "middle" => Ok(("middle", 4)),
        other => Err(format!("`button` is `left`, `right` or `middle`, and `{other}` is none of them")),
    }
}

/// Click a point, `count` times as one click: rule 1. Whether it was
/// done to its end, or a dialog stopped it: rule 7.
async fn clicked(tab: &Tab, x: f64, y: f64, button: (&str, u64), count: u64) -> Result<bool, String> {
    put(tab, x, y);
    if told(tab, "Input.dispatchMouseEvent", json!({ "type": "mouseMoved", "x": x, "y": y })).await?.is_none() {
        return Ok(false);
    }
    for click in 1..=count {
        for (kind, held) in [("mousePressed", button.1), ("mouseReleased", 0)] {
            if told(tab, "Input.dispatchMouseEvent", json!({ "type": kind, "x": x, "y": y, "button": button.0, "buttons": held, "clickCount": click })).await?.is_none() {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

/// A key, as an event states one: what it is called, where it is on a
/// keyboard, its number, and what it types, if anything.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Key {
    key: String,
    code: String,
    number: u64,
    text: Option<String>,
    /// Whether it is typed with Shift held, on the keyboard assumed.
    shifted: bool,
}

/// The key that types `character`, on a US keyboard. One that no key
/// of it types is still a key, of no place: it is what it types.
fn typing(character: char) -> Key {
    let plain = |key: char, code: String, number: u64, shifted: bool| Key { key: key.to_string(), code, number, text: Some(key.to_string()), shifted };
    match character {
        'a'..='z' => plain(character, format!("Key{}", character.to_ascii_uppercase()), u64::from(character.to_ascii_uppercase()), false),
        'A'..='Z' => plain(character, format!("Key{character}"), u64::from(character), true),
        '0'..='9' => plain(character, format!("Digit{character}"), u64::from(character), false),
        ' ' => plain(' ', "Space".to_string(), 32, false),
        '\n' | '\r' => Key { key: "Enter".to_string(), code: "Enter".to_string(), number: 13, text: Some("\r".to_string()), shifted: false },
        '\t' => Key { key: "Tab".to_string(), code: "Tab".to_string(), number: 9, text: None, shifted: false },
        _ => {
            // The keys beside the letters and the digits: unshifted, then shifted.
            const BESIDE: [(char, char, &str, u64); 21] = [
                ('1', '!', "Digit1", 49), ('2', '@', "Digit2", 50), ('3', '#', "Digit3", 51), ('4', '$', "Digit4", 52), ('5', '%', "Digit5", 53),
                ('6', '^', "Digit6", 54), ('7', '&', "Digit7", 55), ('8', '*', "Digit8", 56), ('9', '(', "Digit9", 57), ('0', ')', "Digit0", 48),
                ('-', '_', "Minus", 189), ('=', '+', "Equal", 187), ('[', '{', "BracketLeft", 219), (']', '}', "BracketRight", 221), ('\\', '|', "Backslash", 220),
                (';', ':', "Semicolon", 186), ('\'', '"', "Quote", 222), (',', '<', "Comma", 188), ('.', '>', "Period", 190), ('/', '?', "Slash", 191), ('`', '~', "Backquote", 192),
            ];
            match BESIDE.iter().find(|(unshifted, shifted, _, _)| *unshifted == character || *shifted == character) {
                Some((unshifted, _, code, number)) => plain(character, (*code).to_string(), *number, *unshifted != character),
                None => plain(character, String::new(), 0, false),
            }
        }
    }
}

/// The key `named`, where it is one that is named and types nothing:
/// rule 5.
fn named(name: &str) -> Option<Key> {
    let key = |key: &str, code: &str, number: u64| Some(Key { key: key.to_string(), code: code.to_string(), number, text: None, shifted: false });
    match name {
        "Enter" | "Return" => Some(typing('\n')),
        "Tab" => key("Tab", "Tab", 9),
        "Escape" | "Esc" => key("Escape", "Escape", 27),
        "Backspace" => key("Backspace", "Backspace", 8),
        "Delete" => key("Delete", "Delete", 46),
        "Insert" => key("Insert", "Insert", 45),
        "Space" => Some(typing(' ')),
        "ArrowLeft" | "Left" => key("ArrowLeft", "ArrowLeft", 37),
        "ArrowUp" | "Up" => key("ArrowUp", "ArrowUp", 38),
        "ArrowRight" | "Right" => key("ArrowRight", "ArrowRight", 39),
        "ArrowDown" | "Down" => key("ArrowDown", "ArrowDown", 40),
        "Home" => key("Home", "Home", 36),
        "End" => key("End", "End", 35),
        "PageUp" => key("PageUp", "PageUp", 33),
        "PageDown" => key("PageDown", "PageDown", 34),
        _ => {
            let number: u64 = name.strip_prefix('F')?.parse().ok().filter(|number| (1..=12).contains(number))?;
            key(name, name, 111 + number)
        }
    }
}

/// A modifier key, by any of its names: itself, and its bit.
fn modifier(name: &str) -> Option<(Key, u64)> {
    let key = |key: &str, code: &str, number: u64| Key { key: key.to_string(), code: code.to_string(), number, text: None, shifted: false };
    match name {
        "Control" | "Ctrl" => Some((key("Control", "ControlLeft", 17), CONTROL)),
        "Shift" => Some((key("Shift", "ShiftLeft", 16), SHIFT)),
        "Alt" | "Option" => Some((key("Alt", "AltLeft", 18), ALT)),
        "Meta" | "Cmd" | "Command" | "Super" | "Win" => Some((key("Meta", "MetaLeft", 91), META)),
        _ => None,
    }
}

/// A chord, read: its modifiers, in order, and its key. Rule 5.
fn chord(written: &str) -> Result<(Vec<(Key, u64)>, Key), String> {
    let no = || format!("`{written}` is no key: one is named as a browser names it, `Enter`, `Tab`, `Escape`, `Backspace`, `Delete`, `ArrowDown`, `Home`, `PageUp`, `F5`, or is one character, and a chord is its keys joined by `+`, as `Control+V`");
    // A `+` that is the key itself is the last character, after the
    // `+` that joins it to what is before it.
    let (before, last) = match (written, written.strip_suffix("++")) {
        ("+", _) => ("", "+"),
        (_, Some(before)) => (before, "+"),
        _ => match written.rsplit_once('+') {
            Some((before, last)) => (before, last),
            None => ("", written),
        },
    };
    let mut modifiers = Vec::new();
    for name in before.split('+').filter(|name| !name.is_empty()) {
        modifiers.push(modifier(name).ok_or_else(no)?);
    }
    let mut characters = last.chars();
    let key = match (named(last), characters.next(), characters.next()) {
        (Some(key), _, _) => key,
        (None, Some(character), None) => typing(character),
        _ => return Err(no()),
    };
    Ok((modifiers, key))
}

/// What the browser does itself at a chord: rule 5. A browser that is
/// told of a key does not look it up, as it does one from a keyboard,
/// so it is told this with it.
fn command(key: &Key, modifiers: u64) -> Option<&'static str> {
    let shifted = modifiers & SHIFT != 0;
    if modifiers & !SHIFT != CONTROL && modifiers & !SHIFT != META {
        return None;
    }
    match (key.key.to_ascii_lowercase().as_str(), shifted) {
        ("a", false) => Some("selectAll"),
        ("c", false) => Some("copy"),
        ("x", false) => Some("cut"),
        ("v", false) => Some("paste"),
        ("v", true) => Some("pasteAndMatchStyle"),
        ("z", false) => Some("undo"),
        ("z", true) | ("y", false) => Some("redo"),
        _ => None,
    }
}

/// A key pressed, or let go, with `modifiers` held: rule 1. With
/// `types`, a key that types anything types it.
async fn keyed(tab: &Tab, key: &Key, down: bool, modifiers: u64, types: bool) -> Result<bool, String> {
    let mut event = json!({ "type": if down { "rawKeyDown" } else { "keyUp" }, "key": key.key, "code": key.code, "windowsVirtualKeyCode": key.number, "nativeVirtualKeyCode": key.number, "modifiers": modifiers });
    if let (true, Some(command)) = (down, command(key, modifiers)) {
        event["commands"] = json!([command]);
    }
    if let (true, true, Some(text)) = (down, types, &key.text) {
        event["type"] = json!("keyDown");
        event["text"] = json!(text);
        event["unmodifiedText"] = json!(text);
    }
    Ok(told(tab, "Input.dispatchKeyEvent", event).await?.is_some())
}

/// A key pressed and let go, with `modifiers` held.
async fn struck(tab: &Tab, key: &Key, modifiers: u64, types: bool) -> Result<bool, String> {
    Ok(keyed(tab, key, true, modifiers, types).await? && keyed(tab, key, false, modifiers, types).await?)
}

/// Type `text`, a key at a time: rule 1.
async fn typed(tab: &Tab, text: &str) -> Result<bool, String> {
    for character in text.chars() {
        let key = typing(character);
        if !struck(tab, &key, if key.shifted { SHIFT } else { 0 }, true).await? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Press a chord: its modifiers down in order, its key, and its
/// modifiers up again: rule 5. A key with Control, Alt or Meta held
/// types nothing.
async fn pressed(tab: &Tab, written: &str) -> Result<bool, String> {
    let (modifiers, key) = chord(written)?;
    let mut held = 0;
    for (modifier, bit) in &modifiers {
        held |= bit;
        if !keyed(tab, modifier, true, held, false).await? {
            return Ok(false);
        }
    }
    let types = held & (CONTROL | ALT | META) == 0;
    let done = struck(tab, &key, held | if key.shifted && types { SHIFT } else { 0 }, types).await?;
    for (modifier, bit) in modifiers.iter().rev() {
        held &= !bit;
        if !keyed(tab, modifier, false, held, false).await? {
            return Ok(false);
        }
    }
    Ok(done)
}

/// The tab's page, a moment after something was done to it, as `then`
/// says: rule 6.
pub async fn after(tab: &Tab, then: snapshot::Then) -> Vec<rmcp::model::ContentBlock> {
    tokio::time::sleep(SETTLE).await;
    snapshot::looked(tab, then).await
}

/// `click`: an element, by its reference. Rule 2.
pub async fn click(tab: &Tab, reference: &str, double: bool) -> Result<(), String> {
    snapshot::blocked(tab)?;
    let (_, x, y) = element(tab, reference).await?;
    clicked(tab, x, y, ("left", 1), if double { 2 } else { 1 }).await.map(drop)
}

/// `click_at`: a point. Rule 3.
pub async fn click_at(tab: &Tab, x: f64, y: f64, named: Option<&str>, count: Option<u64>) -> Result<(), String> {
    snapshot::blocked(tab)?;
    let (x, y) = point(x, y)?;
    let count = match count.unwrap_or(1) {
        count @ 1..=3 => count,
        count => return Err(format!("`count` is 1, 2 or 3 clicks as one, and {count} was asked for")),
    };
    clicked(tab, x, y, button(named)?, count).await.map(drop)
}

/// `drag_at`: the pointer pressed at one point, moved to another, and
/// let go. Rule 3.
pub async fn drag_at(tab: &Tab, from: (f64, f64), to: (f64, f64)) -> Result<(), String> {
    snapshot::blocked(tab)?;
    let ((from_x, from_y), (to_x, to_y)) = (point(from.0, from.1)?, point(to.0, to.1)?);
    put(tab, to_x, to_y);
    let moved = |x: f64, y: f64, held: u64| json!({ "type": "mouseMoved", "x": x, "y": y, "button": if held == 0 { "none" } else { "left" }, "buttons": held });
    if told(tab, "Input.dispatchMouseEvent", moved(from_x, from_y, 0)).await?.is_none() || told(tab, "Input.dispatchMouseEvent", json!({ "type": "mousePressed", "x": from_x, "y": from_y, "button": "left", "buttons": 1, "clickCount": 1 })).await?.is_none() {
        return Ok(());
    }
    // Moved in steps, as a hand moves: a page that follows a drag sees it pass.
    const STEPS: u32 = 12;
    for step in 1..=STEPS {
        let part = f64::from(step) / f64::from(STEPS);
        if told(tab, "Input.dispatchMouseEvent", moved(from_x + (to_x - from_x) * part, from_y + (to_y - from_y) * part, 1)).await?.is_none() {
            return Ok(());
        }
    }
    told(tab, "Input.dispatchMouseEvent", json!({ "type": "mouseReleased", "x": to_x, "y": to_y, "button": "left", "buttons": 0, "clickCount": 1 })).await.map(drop)
}

/// `scroll_at`: the wheel turned at a point. Rule 3.
pub async fn scroll_at(tab: &Tab, x: f64, y: f64, dx: f64, dy: f64) -> Result<(), String> {
    snapshot::blocked(tab)?;
    let (x, y) = point(x, y)?;
    if !(dx.is_finite() && dy.is_finite()) || (dx == 0.0 && dy == 0.0) {
        return Err("`dx` and `dy` are how far the wheel turns, in pixels, right and down, and one of them is not nothing".to_string());
    }
    put(tab, x, y);
    if told(tab, "Input.dispatchMouseEvent", json!({ "type": "mouseMoved", "x": x, "y": y })).await?.is_none() {
        return Ok(());
    }
    told(tab, "Input.dispatchMouseEvent", json!({ "type": "mouseWheel", "x": x, "y": y, "deltaX": dx, "deltaY": dy })).await.map(drop)
}

/// `type_text`: text typed where the focus is, and Enter after where
/// asked. Rule 1.
pub async fn type_text(tab: &Tab, text: &str, submit: bool) -> Result<(), String> {
    snapshot::blocked(tab)?;
    if text.is_empty() && !submit {
        return Err("`text` is what to type, and is not empty".to_string());
    }
    if typed(tab, text).await? && submit {
        struck(tab, &typing('\n'), 0, true).await?;
    }
    Ok(())
}

/// `press_key`: a key, or a chord. Rule 5.
pub async fn press_key(tab: &Tab, key: &str) -> Result<(), String> {
    snapshot::blocked(tab)?;
    pressed(tab, key).await.map(drop)
}

/// What an element says of itself to assistive technology: its value,
/// and whether it is checked.
async fn held(tab: &Tab, element: i64) -> (Option<String>, Option<bool>) {
    let Ok(tree) = tab.told("Accessibility.getPartialAXTree", json!({ "backendNodeId": element, "fetchRelatives": false })).await else { return (None, None) };
    let node = tree.pointer("/nodes/0").cloned().unwrap_or(Value::Null);
    let value = node.pointer("/value/value").map(|value| value.as_str().map_or_else(|| value.to_string(), str::to_string));
    let checked = node.get("properties").and_then(Value::as_array).into_iter().flatten().find(|property| property.get("name").and_then(Value::as_str) == Some("checked")).and_then(|property| property.pointer("/value/value")).and_then(Value::as_str).map(|checked| checked == "true");
    (value, checked)
}

/// Text, with each run of white space one space, and none at its ends.
fn collapsed(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The Home key.
fn home() -> Key {
    Key { key: "Home".to_string(), code: "Home".to_string(), number: 36, text: None, shifted: false }
}

/// One option of a select: what it shows, what its `value` is where it
/// states one, and whether it can be chosen.
#[derive(Debug, PartialEq, Eq)]
struct Choice {
    text: String,
    value: Option<String>,
    open: bool,
}

/// The options beneath `node`, as the browser describes a select, in
/// their order. `closed` is whether what holds them is disabled.
fn options(node: &Value, closed: bool, into: &mut Vec<Choice>) {
    let attributes: Vec<&str> = node.get("attributes").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect();
    let attribute = |named: &str| attributes.chunks(2).find(|pair| pair.first().is_some_and(|name| name.eq_ignore_ascii_case(named))).map(|pair| pair.get(1).copied().unwrap_or_default());
    let closed = closed || attribute("disabled").is_some();
    let children = node.get("children").and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
    if node.get("nodeName").and_then(Value::as_str).is_some_and(|name| name.eq_ignore_ascii_case("option")) {
        let written: String = children.iter().filter_map(|child| child.get("nodeValue").and_then(Value::as_str)).collect();
        let text = collapsed(attribute("label").filter(|label| !label.is_empty()).unwrap_or(&written));
        into.push(Choice { text, value: attribute("value").map(str::to_string), open: !closed && attribute("hidden").is_none() });
        return;
    }
    for child in children {
        options(child, closed, into);
    }
}

/// `fill`: a field, set to `value`. Rule 4.
pub async fn fill(tab: &Tab, reference: &str, value: &str) -> Result<(), String> {
    snapshot::blocked(tab)?;
    let (element, x, y) = self::element(tab, reference).await?;
    let described = tab.told("DOM.describeNode", json!({ "backendNodeId": element })).await.map_err(|why| gone(reference, &why))?;
    let tag = described.pointer("/node/nodeName").and_then(Value::as_str).unwrap_or_default().to_ascii_uppercase();
    let attributes: Vec<&str> = described.pointer("/node/attributes").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect();
    let kind = attributes.chunks(2).find(|pair| pair.first().is_some_and(|name| name.eq_ignore_ascii_case("type"))).and_then(|pair| pair.get(1)).map(|kind| kind.to_ascii_lowercase()).unwrap_or_default();
    // A checkbox and a radio: clicked where it is not as asked.
    if tag == "INPUT" && (kind == "checkbox" || kind == "radio") {
        let wanted = match value {
            "true" => true,
            "false" => false,
            other => return Err(format!("`{reference}` is a {kind}, which is set to `true` or `false`, and `{other}` is neither")),
        };
        if held(tab, element).await.1 != Some(wanted) {
            clicked(tab, x, y, ("left", 1), 1).await?;
        }
        return Ok(());
    }
    tab.told("DOM.focus", json!({ "backendNodeId": element })).await.map_err(|why| format!("`{reference}` cannot be filled: it takes no focus ({why})"))?;
    // A select: the arrow keys are pressed to the option, as a person at a keyboard picks one.
    if tag == "SELECT" {
        if attributes.chunks(2).any(|pair| pair.first().is_some_and(|name| name.eq_ignore_ascii_case("multiple") || name.eq_ignore_ascii_case("size"))) {
            return Err(format!("`{reference}` is a list that shows its options, each of which has a `ref` of its own: `click` the one to choose"));
        }
        let whole = tab.told("DOM.describeNode", json!({ "backendNodeId": element, "depth": -1 })).await.map_err(|why| gone(reference, &why))?;
        let mut choices = Vec::new();
        options(whole.get("node").unwrap_or(&Value::Null), false, &mut choices);
        let wanted = collapsed(value);
        let offered = || choices.iter().filter(|choice| choice.open).map(|choice| format!("`{}`", choice.text)).collect::<Vec<_>>().join(", ");
        // Counted among those that can be chosen, which are the ones the keys stop at.
        let place = |text: &str| choices.iter().filter(|choice| choice.open).position(|choice| choice.text == text);
        let Some(to) = place(&wanted).or_else(|| choices.iter().filter(|choice| choice.open).position(|choice| choice.value.as_deref() == Some(value))) else {
            return Err(format!("`{reference}` is a select with no option that is `{value}`. Its options are {}", offered()));
        };
        let text = choices.iter().filter(|choice| choice.open).nth(to).map(|choice| choice.text.clone()).unwrap_or_default();
        let now = self::held(tab, element).await.0.map(|now| collapsed(&now));
        if now.as_deref() != Some(text.as_str()) {
            // From where it is, where that is known, and from the first where it is not.
            let from = match now.as_deref().and_then(place) {
                Some(from) => from,
                None => {
                    if !struck(tab, &home(), 0, false).await? {
                        return Ok(());
                    }
                    0
                }
            };
            let key = named(if to > from { "ArrowDown" } else { "ArrowUp" }).unwrap_or_else(home);
            for _ in 0..to.abs_diff(from) {
                if !struck(tab, &key, 0, false).await? {
                    return Ok(());
                }
            }
        }
        let now = self::held(tab, element).await.0.map(|now| collapsed(&now)).unwrap_or_default();
        if now != text {
            return Err(format!("`{reference}` could not be set to `{value}`: it holds `{now}`. Its options are {}", offered()));
        }
        return Ok(());
    }
    // Anything else that takes text: all of it selected, and replaced.
    let all = json!({ "type": "rawKeyDown", "key": "a", "code": "KeyA", "windowsVirtualKeyCode": 65, "modifiers": CONTROL, "commands": ["selectAll"] });
    if told(tab, "Input.dispatchKeyEvent", all).await?.is_none() {
        return Ok(());
    }
    told(tab, "Input.dispatchKeyEvent", json!({ "type": "keyUp", "key": "a", "code": "KeyA", "windowsVirtualKeyCode": 65, "modifiers": CONTROL })).await?;
    match value.is_empty() {
        true => struck(tab, &named("Delete").unwrap_or_else(home), 0, false).await.map(drop),
        false => told(tab, "Input.insertText", json!({ "text": value })).await.map(drop),
    }
}

/// Wait for the tab's page to have loaded, as far as it does.
async fn loaded(tab: &Tab, mut events: tokio::sync::broadcast::Receiver<crate::browser::Event>) {
    let loading = async {
        loop {
            match events.recv().await {
                Ok(event) if event.method == "Page.loadEventFired" && event.session.as_deref() == Some(tab.session.as_str()) => break,
                Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    };
    let _ = tokio::time::timeout(LOAD, loading).await;
}

/// `navigate`: the tab sent to another path of its frontend, back,
/// forward, or loaded again. Rule 8.
pub async fn navigate(tab: &Tab, path: Option<&str>, to: Option<&str>) -> Result<(), String> {
    snapshot::blocked(tab)?;
    let origin = tab.proxy.origin();
    let events = tab.control.events();
    match (path, to) {
        (Some(path), None) => {
            let head = diverge_sdk::shared::containers::frontend::request::Head { method: "GET".to_string(), path: path.to_string(), headers: Vec::new() };
            if !path.starts_with('/') || !head.reachable() {
                return Err(format!("`path` is a path of this tab's frontend, beneath `/frontend`, as `/frontend/settings`, and `{path}` is not one: a tab stays on its frontend"));
            }
            let gone = told(tab, "Page.navigate", json!({ "url": format!("{origin}{path}") })).await?;
            if let Some(why) = gone.as_ref().and_then(|gone| gone.get("errorText")).and_then(Value::as_str).filter(|why| !why.is_empty()) {
                return Err(format!("the page did not load: {why}"));
            }
        }
        (None, Some("reload")) => drop(told(tab, "Page.reload", json!({})).await?),
        (None, Some(way @ ("back" | "forward"))) => {
            let history = tab.told("Page.getNavigationHistory", json!({})).await?;
            let at = history.get("currentIndex").and_then(Value::as_i64).unwrap_or_default();
            let entries: &[Value] = history.get("entries").and_then(Value::as_array).map_or(&[], Vec::as_slice);
            let wanted = usize::try_from(if way == "back" { at - 1 } else { at + 1 }).ok().and_then(|place| entries.get(place));
            // Rule 8: only among the pages of its frontend.
            let Some(entry) = wanted.filter(|entry| entry.get("url").and_then(Value::as_str).is_some_and(|address| address.starts_with(&format!("{origin}/")))) else {
                return Err(format!("there is no page to go {way} to: the tab has been nowhere {}", if way == "back" { "before this" } else { "after this" }));
            };
            drop(told(tab, "Page.navigateToHistoryEntry", json!({ "entryId": entry.get("id") })).await?);
        }
        (None, Some(other)) => return Err(format!("`to` is `back`, `forward` or `reload`, and `{other}` is none of them")),
        _ => return Err("give `path`, where to go within this frontend, or `to`, which is `back`, `forward` or `reload`: one of them".to_string()),
    }
    loaded(tab, events).await;
    Ok(())
}

/// `wait_for`: until the page says `text`, or with `gone`, says it no
/// longer, for `seconds` at most. An error where it did not.
pub async fn wait_for(tab: &Tab, text: &str, gone: bool, seconds: Option<u64>) -> Result<(), String> {
    if text.is_empty() {
        return Err("give `text`, what the page is to say, or `text_gone`, what it is to say no longer: one of them, and not empty".to_string());
    }
    let seconds = match seconds.unwrap_or(WAIT.0) {
        0 => return Err("`seconds` is how long to wait at most, and is at least 1".to_string()),
        seconds if seconds > WAIT.1 => return Err(format!("`seconds` is {} at most, and {seconds} was asked for", WAIT.1)),
        seconds => seconds,
    };
    let until = Instant::now() + Duration::from_secs(seconds);
    loop {
        snapshot::blocked(tab)?;
        if snapshot::says(tab).await?.contains(text) != gone {
            return Ok(());
        }
        if Instant::now() >= until {
            return Err(match gone {
                true => format!("the page still says `{text}` after {seconds} seconds"),
                false => format!("the page did not come to say `{text}` in {seconds} seconds"),
            });
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}

/// `handle_dialog`: the question a page asks, answered. Rule 7.
pub async fn handle_dialog(tab: &Tab, accept: bool, text: Option<&str>) -> Result<Value, String> {
    let Some(dialog) = tab.asks() else { return Err("the tab's page has no dialog open: there is nothing to answer".to_string()) };
    let mut answer = json!({ "accept": accept });
    if let Some(text) = text {
        answer["promptText"] = json!(text);
    }
    tab.told("Page.handleJavaScriptDialog", answer).await?;
    // The browser says it has closed in a moment: until then the tab still states it. A dialog the page opens next is another.
    for _ in 0..100 {
        if tab.asks().is_none_or(|open| open.number != dialog.number) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    Ok(json!({ "answered": dialog.said(), "accepted": accept }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_named_as_a_browser_names_it() {
        // Rule 5: what types, and where it is on a keyboard.
        assert_eq!(typing('a'), Key { key: "a".to_string(), code: "KeyA".to_string(), number: 65, text: Some("a".to_string()), shifted: false });
        assert_eq!((typing('Q').code, typing('Q').shifted, typing('7').code, typing('&').code, typing('&').shifted), ("KeyQ".to_string(), true, "Digit7".to_string(), "Digit7".to_string(), true));
        assert_eq!((typing('?').code, typing('?').shifted, typing('/').shifted, typing(' ').code), ("Slash".to_string(), true, false, "Space".to_string()));
        // What no key of the keyboard types is what it types.
        assert_eq!(typing('é'), Key { key: "é".to_string(), code: String::new(), number: 0, text: Some("é".to_string()), shifted: false });
        assert_eq!((typing('\n').key, typing('\n').number), ("Enter".to_string(), 13));
        // The keys that are named.
        assert_eq!((named("Escape").map(|key| key.number), named("ArrowDown").map(|key| key.code), named("F5").map(|key| key.number), named("F13"), named("Bogus")), (Some(27), Some("ArrowDown".to_string()), Some(116), None, None));
    }

    #[test]
    fn a_chord_is_its_keys_joined() {
        let read = |written: &str| chord(written).map(|(modifiers, key)| (modifiers.into_iter().map(|(key, _)| key.key).collect::<Vec<_>>().join(","), key.key));
        assert_eq!(read("Enter"), Ok((String::new(), "Enter".to_string())));
        assert_eq!(read("Control+V"), Ok(("Control".to_string(), "V".to_string())));
        assert_eq!(read("Ctrl+Shift+ArrowLeft"), Ok(("Control,Shift".to_string(), "ArrowLeft".to_string())));
        assert_eq!(read("Cmd+a"), Ok(("Meta".to_string(), "a".to_string())));
        // A `+` that is the key itself.
        assert_eq!((read("+"), read("Control++")), (Ok((String::new(), "+".to_string())), Ok(("Control".to_string(), "+".to_string()))));
        for no in ["", "Control+", "Hyper+a", "Control+Bogus", "ab"] {
            assert!(read(no).expect_err("no key").contains("is no key"), "{no}");
        }
    }

    #[test]
    fn the_options_of_a_select_are_read_in_order() {
        let option = |text: &str, attributes: Value| json!({ "nodeName": "OPTION", "attributes": attributes, "children": [{ "nodeName": "#text", "nodeValue": text }] });
        let select = json!({ "nodeName": "SELECT", "attributes": ["aria-label", "Color"], "children": [
            option("  Red\n ", json!(["value", "r"])),
            option("Green", json!(["disabled", ""])),
            { "nodeName": "OPTGROUP", "attributes": ["label", "More", "disabled", ""], "children": [option("Grey", json!([]))] },
            option("ignored", json!(["label", "Blue  sky", "value", "b"])),
        ] });
        let mut read = Vec::new();
        options(&select, false, &mut read);
        let choice = |text: &str, value: Option<&str>, open: bool| Choice { text: text.to_string(), value: value.map(str::to_string), open };
        assert_eq!(read, vec![choice("Red", Some("r"), true), choice("Green", None, false), choice("Grey", None, false), choice("Blue sky", Some("b"), true)]);
    }

    #[test]
    fn a_chord_that_is_the_browsers_own_does_it() {
        let of = |written: &str| {
            let (modifiers, key) = chord(written).expect("a chord");
            command(&key, modifiers.iter().fold(0, |held, (_, bit)| held | bit))
        };
        assert_eq!((of("Control+a"), of("Control+C"), of("Meta+x"), of("Control+V"), of("Control+z")), (Some("selectAll"), Some("copy"), Some("cut"), Some("paste"), Some("undo")));
        assert_eq!((of("Control+Shift+Z"), of("Control+y"), of("Control+Shift+V")), (Some("redo"), Some("redo"), Some("pasteAndMatchStyle")));
        // A key by itself, with Shift or Alt, or another letter, is no command.
        assert_eq!((of("a"), of("Shift+A"), of("Alt+a"), of("Control+Alt+a"), of("Control+b"), of("Control+Enter")), (None, None, None, None, None, None));
    }

    #[test]
    fn a_point_is_within_the_page() {
        assert_eq!((point(0.0, 0.0), point(1279.0, 799.5)), (Ok((0.0, 0.0)), Ok((1279.0, 799.5))));
        for (x, y) in [(-1.0, 5.0), (1280.0, 5.0), (5.0, 800.0), (f64::NAN, 1.0)] {
            assert!(point(x, y).is_err(), "{x},{y}");
        }
        assert_eq!((button(None), button(Some("right"))), (Ok(("left", 1)), Ok(("right", 2))));
        assert!(button(Some("fourth")).is_err());
    }

    /// The reference a snapshot gives the line that begins so.
    fn reference(read: &str, line: &str) -> String {
        let found = read.lines().find(|found| found.trim_start().starts_with(line)).unwrap_or_else(|| panic!("no line `{line}` in:\n{read}"));
        let from = found.find("[ref=").unwrap_or_else(|| panic!("no reference in `{found}`")) + 5;
        found[from..from + found[from..].find(']').expect("its end")].to_string()
    }

    #[tokio::test]
    async fn a_real_page_is_acted_on() {
        use crate::proxy::tests::{named, tool};
        use crate::snapshot::{Then, looked, says, snapshot};
        use crate::tabs::tests::{handed, until};
        if !crate::browser::for_tests() {
            return;
        }
        let address = tool().await;
        let state = handed(&[(&named(), &address)]);
        let (tab, _) = state.tabs.opened(&state, &named().link()).await.expect("opened");
        let tab = &*tab;
        let said = |text: &'static str| async move { says(tab).await.is_ok_and(|said| said.contains(text)) };

        // Rule 8: sent to another page of its frontend, and nowhere else.
        navigate(tab, Some("/frontend/act"), None).await.expect("sent");
        assert_eq!(tab.at().await, ("Act".to_string(), "/frontend/act".to_string()));
        for no in ["/secret", "http://example.com/frontend/", "frontend/act", "//example.com/frontend/"] {
            assert!(navigate(tab, Some(no), None).await.expect_err("refused").contains("a tab stays on its frontend"), "{no}");
        }
        assert!(navigate(tab, None, None).await.is_err() && navigate(tab, Some("/frontend/"), Some("back")).await.is_err() && navigate(tab, None, Some("sideways")).await.is_err());

        // Rules 2 and 4: each field filled whole, by its reference.
        let read = snapshot(tab).await.expect("a snapshot");
        let of = |line: &str| reference(&read, line);
        fill(tab, &of("- textbox \"Name\""), "alice").await.expect("a field");
        fill(tab, &of("- textbox \"Notes\""), "two words").await.expect("a text area");
        fill(tab, &of("- combobox \"Color\""), "Blue sky").await.expect("a select");
        fill(tab, &of("- checkbox \"Agree\""), "true").await.expect("a checkbox");
        fill(tab, &of("- checkbox \"Agree\""), "true").await.expect("a checkbox that is so already");
        click(tab, &of("- button \"Save\""), false).await.expect("a click");
        until(|| said("[saved alice/two words/b/true/"), "the page says what it was filled with").await;
        // A select by an option's value, back past one that cannot be chosen; a field emptied; a checkbox cleared.
        fill(tab, &of("- combobox \"Color\""), "Green").await.expect("a select");
        fill(tab, &of("- combobox \"Color\""), "Red").await.expect("a select");
        fill(tab, &of("- combobox \"Color\""), "b").await.expect("a select, by a value");
        fill(tab, &of("- combobox \"Color\""), "Green").await.expect("a select");
        fill(tab, &of("- textbox \"Name\""), "").await.expect("a field emptied");
        fill(tab, &of("- checkbox \"Agree\""), "false").await.expect("a checkbox cleared");
        click(tab, &of("- button \"Clear\""), false).await.expect("a click");
        click(tab, &of("- button \"Save\""), true).await.expect("a double click");
        until(|| said("[saved /two words/Green/false/"), "the page says what it was filled with again").await;
        until(|| said("[twice]"), "the page was clicked twice as one").await;
        // What is refused, saying why.
        assert!(fill(tab, &of("- combobox \"Color\""), "Purple").await.expect_err("no option").contains("Its options are `Red`, `Green`, `Blue sky`"));
        assert!(fill(tab, &of("- combobox \"Color\""), "Grey").await.expect_err("not to be chosen").contains("no option that is `Grey`"));
        assert!(fill(tab, &of("- checkbox \"Agree\""), "yes").await.expect_err("neither").contains("`true` or `false`"));
        assert!(click(tab, "e999", false).await.expect_err("no reference").contains("was not in this tab's last snapshot"));

        // Rule 6, and waiting: what comes late is waited for.
        click(tab, &of("- button \"Clear\""), false).await.expect("a click");
        click(tab, &of("- button \"Later\""), false).await.expect("a click");
        wait_for(tab, "[arrived]", false, Some(10)).await.expect("it arrived");
        click(tab, &of("- button \"Clear\""), false).await.expect("a click");
        wait_for(tab, "[arrived]", true, Some(10)).await.expect("it went");
        assert!(wait_for(tab, "never said", false, Some(1)).await.expect_err("never").contains("did not come to say `never said` in 1 seconds"));
        assert!(wait_for(tab, "Act", true, Some(1)).await.expect_err("still").contains("still says `Act`"));
        assert!(wait_for(tab, "", false, None).await.is_err() && wait_for(tab, "x", false, Some(0)).await.is_err() && wait_for(tab, "x", false, Some(601)).await.is_err());

        // Rules 1, 3 and 5: a point, a key, a chord, typing, a drag and the wheel, as the page receives them.
        click_at(tab, 100.0, 500.0, None, None).await.expect("a point");
        until(|| said("[down 100,500 0 1][up 100,500 false]"), "the page was pressed at the point").await;
        press_key(tab, "Control+a").await.expect("a chord");
        press_key(tab, "Escape").await.expect("a key");
        press_key(tab, "Control+Shift+ArrowLeft").await.expect("a chord");
        type_text(tab, "Hi?", false).await.expect("typed");
        until(|| said("[key C-Control ControlLeft][key C-a KeyA][key Escape Escape][key C-Control ControlLeft][key C-S-Shift ShiftLeft][key C-S-ArrowLeft ArrowLeft][key S-H KeyH][key i KeyI][key S-? Slash]"), "the page was sent the keys").await;
        click(tab, &of("- button \"Clear\""), false).await.expect("a click");
        click_at(tab, 640.0, 700.0, Some("right"), Some(2)).await.expect("a point");
        until(|| said("[down 640,700 2 1][up 640,700 false][down 640,700 2 2]"), "the page was pressed twice with the other button").await;
        click(tab, &of("- button \"Clear\""), false).await.expect("a click");
        drag_at(tab, (100.0, 500.0), (400.0, 650.0)).await.expect("a drag");
        until(|| said("[down 100,500 0 1][up 400,650 true]"), "the page was dragged across").await;
        scroll_at(tab, 300.0, 600.0, 0.0, 240.0).await.expect("the wheel");
        until(|| said("[wheel 0,240]"), "the wheel was turned").await;
        assert!(click_at(tab, 1280.0, 10.0, None, None).await.is_err() && click_at(tab, 5.0, 5.0, Some("fourth"), None).await.is_err() && click_at(tab, 5.0, 5.0, None, Some(4)).await.is_err());
        assert!(scroll_at(tab, 5.0, 5.0, 0.0, 0.0).await.is_err() && drag_at(tab, (5.0, 5.0), (5.0, 900.0)).await.is_err() && press_key(tab, "Hyper+a").await.is_err() && type_text(tab, "", false).await.is_err());
        // Typed where the focus is, and Enter after.
        click(tab, &of("- textbox \"Notes\""), false).await.expect("a click");
        type_text(tab, " & more", true).await.expect("typed");
        click(tab, &of("- button \"Clear\""), false).await.expect("a click");
        click(tab, &of("- button \"Save\""), false).await.expect("a click");
        until(|| said("[saved /two words & more /Green/false/"), "what was typed was added to the field, and Enter after it").await;

        // Rule 5: a chord that is the browser's own does it: all of a field is selected, and typed over.
        click(tab, &of("- textbox \"Name\""), false).await.expect("a click");
        type_text(tab, "first", false).await.expect("typed");
        press_key(tab, "Control+a").await.expect("a chord");
        type_text(tab, "zed", false).await.expect("typed");
        click(tab, &of("- button \"Clear\""), false).await.expect("a click");
        click(tab, &of("- button \"Save\""), false).await.expect("a click");
        until(|| said("[saved zed/"), "all of the field was selected, and typed over").await;

        // Rule 7: a dialog stops what opened it, and everything else, until it is answered.
        click(tab, &of("- button \"Clear\""), false).await.expect("a click");
        click(tab, &of("- button \"Ask\""), false).await.expect("a click that opens a dialog");
        let asked = serde_json::to_value(after(tab, Then::Snapshot).await).expect("JSON")[0]["text"].as_str().expect("text").to_string();
        assert!(asked.contains("the page opened a dialog") && asked.contains("\"message\":\"Sure?\"") && asked.contains("\"type\":\"confirm\""), "{asked}");
        for refused in [click(tab, &of("- button \"Save\""), false).await, press_key(tab, "Enter").await, wait_for(tab, "x", false, Some(1)).await, navigate(tab, None, Some("reload")).await, snapshot(tab).await.map(drop)] {
            assert!(refused.expect_err("a dialog is open").contains("`handle_dialog` answers it"));
        }
        // Answered, the page goes on to its next, which is another.
        assert_eq!(handle_dialog(tab, true, None).await.expect("answered"), json!({ "answered": { "type": "confirm", "message": "Sure?" }, "accepted": true }));
        until(|| async { tab.asks().is_some_and(|dialog| dialog.kind == "prompt") }, "the page asks its next").await;
        assert_eq!(handle_dialog(tab, true, Some("alice")).await.expect("answered"), json!({ "answered": { "type": "prompt", "message": "Who?", "default": "nobody" }, "accepted": true }));
        until(|| said("[confirm true][prompt alice]"), "the page had its answers").await;
        assert!(handle_dialog(tab, true, None).await.expect_err("none open").contains("has no dialog open"));
        assert!(tab.asks().is_none());

        // Rule 8: back and forward among the pages it has been at, and loaded again.
        navigate(tab, None, Some("back")).await.expect("back");
        assert_eq!(tab.at().await.1, "/frontend/");
        assert!(navigate(tab, None, Some("back")).await.expect_err("nowhere").contains("there is no page to go back to"));
        // Rule 2: a reference from before is of a page that has gone.
        assert!(click(tab, &of("- button \"Save\""), false).await.expect_err("gone").contains("is no longer on the page"));
        navigate(tab, None, Some("forward")).await.expect("forward");
        assert_eq!(tab.at().await.1, "/frontend/act");
        assert!(navigate(tab, None, Some("forward")).await.expect_err("nowhere").contains("there is no page to go forward to"));
        navigate(tab, None, Some("reload")).await.expect("loaded again");
        // A page opens no window of its own: a tab is one page.
        let read = snapshot(tab).await.expect("a snapshot");
        click(tab, &reference(&read, "- link \"Elsewhere\""), false).await.expect("a link to a new window");
        click(tab, &reference(&read, "- button \"Window\""), false).await.expect("a click that opens a window");
        until(|| said("[window "), "the page asked for a window").await;
        // Rule 9 of the tabs: each is closed as it appears, and the tab is said to have tried, once.
        until(|| async { tab.windows.load(std::sync::atomic::Ordering::SeqCst) == 2 }, "both windows were seen").await;
        until(
            || async {
                let pages = tab.control.told(None, "Target.getTargets", json!({})).await.expect("the targets");
                pages["targetInfos"].as_array().expect("a list").iter().filter(|target| target["type"] == json!("page")).count() == 2
            },
            "the windows were closed: the tab's page is left, and the browser's own",
        )
        .await;
        let tried = serde_json::to_value(looked(tab, Then::None).await).expect("JSON");
        assert!(tried[0]["text"].as_str().expect("text").contains("tried to open another window") && tried[1]["text"].as_str().expect("text").starts_with("tab t1"), "{tried}");
        assert_eq!(serde_json::to_value(looked(tab, Then::None).await).expect("JSON").as_array().map(Vec::len), Some(1));
        let pages = tab.control.told(None, "Target.getTargets", json!({})).await.expect("the targets");
        assert_eq!(pages["targetInfos"].as_array().expect("a list").iter().filter(|target| target["type"] == json!("page") && target["url"].as_str().is_some_and(|address| address.starts_with(&tab.proxy.origin()))).count(), 1, "{pages}");
        assert_eq!(tab.at().await.1, "/frontend/act");
        // A link, clicked, is the page's own way to another.
        click(tab, &reference(&read, "- link \"Home\""), false).await.expect("a link");
        until(|| async { tab.at().await.1 == "/frontend/" }, "the link was followed").await;
        assert!(serde_json::to_value(looked(tab, Then::Snapshot).await).expect("JSON")[0]["text"].as_str().expect("text").contains("- heading \"hello\""));
        state.tabs.closed("t1").await.expect("closed");
    }
}
