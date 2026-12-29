//! The arguments a tool of this image is made with: the `arguments` of
//! its template.

use diverge_sdk::civilization::key::exact;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

// Every member is stated here and nowhere else: `--schema` prints this
// type's JSON Schema, which is the `schema` of the image's
// `.diverge/DIVERGE.md`, and `/register` reads the arguments as this
// type. An unknown member is refused, so a misspelled setting is never
// silently ignored.

/// Which tools' frontends the agent may open.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(example = example())]
pub struct Arguments {
    /// The tools whose frontends the agent may open: the word `"all"`, or
    /// a list, each entry of which adds the tools it names.
    pub tools: Tools,
}

/// Every tool, or those a list names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(untagged, expecting = "`tools` is `\"all\"`, or a list of: `\"self\"`; an agent, `{\"agent\":{\"template\":…,\"index\":…}}`, which is never given by name; tags, `{\"any_tags\":[…]}` or `{\"all_tags\":[…]}`; a tool, `{\"template\":…,\"owner\":…}`, whose owner is `\"template\"` or an agent")]
pub enum Tools {
    /// Every tool.
    All(All),
    /// The tools any entry names.
    Only(Vec<Entry>),
}

/// The word `"all"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum All {
    /// Every tool.
    All,
}

/// The word `"self"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Itself {
    /// The tools of the agent that has this Frontend.
    #[serde(rename = "self")]
    Itself,
}

/// Some tools.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(untagged)]
pub enum Entry {
    /// Every tool the agent that has this Frontend has, attached to it or
    /// of its template.
    Itself(Itself),
    /// Every tool one agent has, attached to it or of its template.
    Agent(OfAgent),
    /// One tool.
    Tool(exact::Tool),
    /// The tools that carry some tags.
    Tags(Tags),
}

/// One agent's tools.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OfAgent {
    /// The agent, by its template and index.
    pub agent: exact::Agent,
}

/// Tags: at least one, in either member or both.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Tags {
    /// The tool carries any one of these.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub any_tags: Vec<String>,
    /// The tool carries every one of these.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub all_tags: Vec<String>,
}

/// A template's arguments, as an example of them: the frontends of the
/// agent's own tools.
fn example() -> Value {
    json!({ "tools": ["self"] })
}

impl Arguments {
    /// The arguments `given`, or why they are none. An entry of no tags
    /// is refused: to the civilization, no tags is every tool.
    pub fn read(given: Value) -> Result<Arguments, String> {
        let arguments: Arguments = serde_json::from_value(given).map_err(|error| error.to_string())?;
        if let Tools::Only(entries) = &arguments.tools
            && entries.iter().any(|entry| matches!(entry, Entry::Tags(tags) if tags.any_tags.is_empty() && tags.all_tags.is_empty()))
        {
            return Err("an entry of `tools` names tags, and has none: give `any_tags` or `all_tags` at least one".to_string());
        }
        Ok(arguments)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_arguments_are_read() {
        let read = |tools: Value| Arguments::read(json!({ "tools": tools })).map(|arguments| arguments.tools);
        assert_eq!(read(json!("all")), Ok(Tools::All(All::All)));
        assert_eq!(read(json!([])), Ok(Tools::Only(Vec::new())));
        let entries = json!(["self", { "agent": { "template": "9f2c", "index": 2 } }, { "any_tags": ["frontends"] }, { "template": "77aa", "owner": "template" }, { "template": "77aa", "owner": { "agent": { "template": "9f2c", "index": 1 } } }]);
        let Ok(Tools::Only(all)) = read(entries.clone()) else { panic!("a list") };
        assert!(matches!(all.as_slice(), [Entry::Itself(_), Entry::Agent(_), Entry::Tags(_), Entry::Tool(_), Entry::Tool(_)]));
        assert_eq!(serde_json::to_value(&all).expect("JSON"), entries);
    }

    #[test]
    fn what_is_neither_is_refused() {
        for wrong in [json!("any"), json!("self"), json!(["all"]), json!(["self", "all"]), json!({ "agent": { "template": "9f2c", "index": 2 } }), json!([{ "any_tags": ["a"], "template": "77aa" }]), json!([{ "tag": "a" }])] {
            assert!(Arguments::read(json!({ "tools": wrong })).is_err(), "{wrong}");
        }
        assert!(Arguments::read(json!({})).is_err() && Arguments::read(json!({ "tools": "all", "other": 1 })).is_err());
        // An agent has no name here, as an agent or as an owner.
        for named in [json!([{ "agent": { "name": "helper" } }]), json!([{ "agent": { "template": "9f2c", "index": 2, "name": "helper" } }]), json!([{ "template": "77aa", "owner": { "agent": { "name": "helper" } } }])] {
            assert!(Arguments::read(json!({ "tools": named })).expect_err("refused").contains("never given by name"), "{named}");
        }
        // No tags is not every tool.
        for none in [json!([{}]), json!([{ "any_tags": [] }]), json!(["self", { "any_tags": [], "all_tags": [] }])] {
            assert!(Arguments::read(json!({ "tools": none })).expect_err("refused").contains("has none"), "{none}");
        }
    }
}
