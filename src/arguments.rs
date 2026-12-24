//! The arguments a tool of this image is made with: the `arguments` of
//! its template.

use diverge_sdk::shared::permission::{Reach, tools};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

// Every member is stated here and nowhere else: `--schema` prints this
// type's JSON Schema, which is the `schema` of the image's
// `.diverge/DIVERGE.md`, and `/register` reads the arguments as this
// type. An unknown member is refused, so a misspelled setting is never
// silently ignored.

/// Which tools' frontends the agent may open. Whoever may open a tool's
/// frontend may do whatever a person could do there, so this is what
/// the agent is trusted with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(example = example())]
pub struct Arguments {
    /// The tools whose frontends the agent may open. One of: the word
    /// `"any"`, every one; a list, `{"tools": [{"template": "…",
    /// "owner": {"agent": {"template": "…", "index": 0}}}]}`, exactly
    /// those, where an `owner` is one agent or the word `"template"`;
    /// or tags, `{"any_tags": ["frontends"]}`, those that carry them. A
    /// list of none, `{"tools": []}`, is no tool. Required: nothing is
    /// allowed by leaving it out.
    pub tools: Reach<tools::Listed>,
}

/// A template's arguments, as an example of them: every tool's
/// frontend.
fn example() -> Value {
    json!({ "tools": "any" })
}

impl Arguments {
    /// The tools reached, as the civilization's grant states a reach over
    /// them.
    pub fn tools(&self) -> tools::Within {
        match self.tools.clone() {
            Reach::Any => tools::Within::Any,
            Reach::Listed(listed) => tools::Within::Tools(listed.tools),
            Reach::Tags(tags) => tools::Within::Only(tags),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_arguments_are_read() {
        // The example the schema gives is arguments.
        let read: Arguments = serde_json::from_value(example()).expect("the example is arguments");
        assert_eq!(serde_json::to_value(schemars::schema_for!(Arguments)).expect("JSON")["examples"], json!([example()]));
        assert_eq!(serde_json::to_value(read.tools()).expect("JSON"), json!("any"));
        // The reach is `"any"`, a list, or tags.
        let listed = json!({ "tools": [{ "template": "77aa", "owner": { "agent": { "template": "9f2c", "index": 0 } } }, { "template": "88bb", "owner": "template" }] });
        for reach in [listed, json!({ "any_tags": ["frontends"] }), json!({ "tools": [] })] {
            let read: Arguments = serde_json::from_value(json!({ "tools": reach })).expect("the arguments");
            assert_eq!(serde_json::to_value(read.tools()).expect("JSON"), reach);
        }
        // It is required, nothing else is taken, the two kinds of tool there were are none, and the words that reach nothing for a tool are no reach.
        for wrong in [json!({}), json!({ "tools": "any", "idle_seconds": 60 }), json!({ "dependency_tools": "any", "standalone_tools": "any" }), json!({ "tools": "attached" }), json!({ "tools": "self" })] {
            assert!(serde_json::from_value::<Arguments>(wrong.clone()).is_err(), "{wrong}");
        }
    }
}
