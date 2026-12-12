//! The arguments a tool of this image is made with: the `arguments` of
//! its template.

use diverge_sdk::shared::permission::{Reach, dependency_tools, standalone_tools};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

// Every member is stated here and nowhere else: `--schema` prints this
// type's JSON Schema, which is the `schema` of the image's
// `.diverge/DIVERGE.md`, and `/register` reads the arguments as this
// type. An unknown member is refused, so a misspelled setting is never
// silently ignored.

/// The arguments a Frontend is made with: which tools' frontends its
/// agent may open. Both are required, and nothing else is taken.
///
/// Whoever may open a tool's frontend may do whatever a person could
/// do there, so these are what the agent is trusted with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(example = example())]
pub struct Arguments {
    /// The dependency tools whose frontends the agent may open. One
    /// of: the word `"any"`, every one; a list, `{"tools":
    /// [{"template": "…", "owner": {"agent": {"template": "…",
    /// "index": 0}}}]}`, exactly those, where an `owner` is one agent
    /// or the word `"template"`; or tags, `{"any_tags":
    /// ["frontends"]}`, those that carry them. A list of none,
    /// `{"tools": []}`, is no dependency tool.
    pub dependency_tools: Reach<dependency_tools::Listed>,
    /// The standalone tools whose frontends the agent may open. One
    /// of: the word `"any"`, every one; a list, `{"tools":
    /// [{"template": "…", "index": 0}]}`, exactly those; or tags,
    /// `{"any_tags": ["frontends"]}`. A list of none, `{"tools": []}`,
    /// is no standalone tool.
    pub standalone_tools: Reach<standalone_tools::Listed>,
}

/// A template's arguments, as an example of them: every dependency
/// tool's frontend, and no standalone tool's.
fn example() -> Value {
    json!({ "dependency_tools": "any", "standalone_tools": { "tools": [] } })
}

impl Arguments {
    /// The dependency tools reached, as the daemon's grant states a
    /// reach over them.
    pub fn dependency_tools(&self) -> dependency_tools::Within {
        match self.dependency_tools.clone() {
            Reach::Any => dependency_tools::Within::Any,
            Reach::Listed(listed) => dependency_tools::Within::Tools(listed.tools),
            Reach::Tags(tags) => dependency_tools::Within::Only(tags),
        }
    }

    /// The standalone tools reached, as the daemon's grant states a
    /// reach over them.
    pub fn standalone_tools(&self) -> standalone_tools::Within {
        match self.standalone_tools.clone() {
            Reach::Any => standalone_tools::Within::Any,
            Reach::Listed(listed) => standalone_tools::Within::Tools(listed.tools),
            Reach::Tags(tags) => standalone_tools::Within::Only(tags),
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
        assert_eq!((serde_json::to_value(read.dependency_tools()).expect("JSON"), serde_json::to_value(read.standalone_tools()).expect("JSON")), (json!("any"), json!({ "tools": [] })));
        // Each reach is `"any"`, a list, or tags.
        let own = json!({ "tools": [{ "template": "77aa", "owner": { "agent": { "template": "9f2c", "index": 0 } } }, { "template": "88bb", "owner": "template" }] });
        let one = json!({ "tools": [{ "template": "66cc", "index": 3 }] });
        let tagged = json!({ "any_tags": ["frontends"] });
        for (dependency, standalone) in [(own, one), (tagged.clone(), tagged), (json!({ "tools": [] }), json!("any"))] {
            let read: Arguments = serde_json::from_value(json!({ "dependency_tools": dependency, "standalone_tools": standalone })).expect("the arguments");
            assert_eq!((serde_json::to_value(read.dependency_tools()).expect("JSON"), serde_json::to_value(read.standalone_tools()).expect("JSON")), (dependency, standalone));
        }
        // Both are required, nothing else is taken, and the words that reach nothing for a tool are no reach.
        assert!(serde_json::from_value::<Arguments>(json!({ "dependency_tools": "any" })).is_err());
        assert!(serde_json::from_value::<Arguments>(json!({ "standalone_tools": "any" })).is_err());
        assert!(serde_json::from_value::<Arguments>(json!({ "dependency_tools": "any", "standalone_tools": "any", "idle_seconds": 60 })).is_err());
        for word in ["attached", "self"] {
            assert!(serde_json::from_value::<Arguments>(json!({ "dependency_tools": word, "standalone_tools": "any" })).is_err(), "{word}");
        }
    }
}
