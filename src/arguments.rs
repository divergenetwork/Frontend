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
    /// an object, each member of which adds the tools it names.
    pub tools: Tools,
}

/// Every tool, or those an object names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(untagged, expecting = "`tools` is `\"all\"`, or an object of all five of: `self`, true or false; `agents`, a list of `{\"template\":…,\"index\":…}`; `tags`, a list of tags; `instance_scoped`, a list of `{\"template\":…,\"owner\":{\"template\":…,\"index\":…}}`; `template_scoped`, a list of tool template ids. A list may be empty, and an agent is never given by name")]
pub enum Tools {
    /// Every tool.
    All(All),
    /// The tools any member names.
    Only(Only),
}

/// The word `"all"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum All {
    /// Every tool.
    All,
}

/// Some tools. Every member is required, and a list may be empty. An
/// agent's tools are those attached to it and those of its template.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Only {
    /// Whether to add the tools of the agent that has this Frontend.
    #[serde(rename = "self")]
    pub itself: bool,
    /// Add these agents' tools.
    pub agents: Vec<exact::Agent>,
    /// Add the tools that carry any one of these tags.
    pub tags: Vec<String>,
    /// Add these tools, each one agent's own.
    pub instance_scoped: Vec<InstanceScoped>,
    /// Add these shared tools, each by its tool template's id.
    pub template_scoped: Vec<String>,
}

/// A tool that is one agent's own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct InstanceScoped {
    /// The tool template, by id.
    pub template: String,
    /// The agent whose it is.
    pub owner: exact::Agent,
}

/// A template's arguments, as an example of them: the frontends of the
/// agent's own tools.
fn example() -> Value {
    json!({ "tools": { "self": true, "agents": [], "tags": [], "instance_scoped": [], "template_scoped": [] } })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(tools: Value) -> Result<Tools, String> {
        serde_json::from_value::<Arguments>(json!({ "tools": tools })).map(|arguments| arguments.tools).map_err(|error| error.to_string())
    }

    #[test]
    fn the_arguments_are_read() {
        assert_eq!(read(json!("all")), Ok(Tools::All(All::All)));
        assert_eq!(read(json!({ "self": false, "agents": [], "tags": [], "instance_scoped": [], "template_scoped": [] })), Ok(Tools::Only(Only::default())));
        let agent = exact::Agent { template: "9f2c".to_string(), index: 2 };
        let whole = json!({ "self": true, "agents": [{ "template": "9f2c", "index": 2 }], "tags": ["frontends"], "instance_scoped": [{ "template": "77aa", "owner": { "template": "9f2c", "index": 2 } }], "template_scoped": ["66cc"] });
        let only = Only { itself: true, agents: vec![agent.clone()], tags: vec!["frontends".to_string()], instance_scoped: vec![InstanceScoped { template: "77aa".to_string(), owner: agent }], template_scoped: vec!["66cc".to_string()] };
        assert_eq!(read(whole.clone()), Ok(Tools::Only(only.clone())));
        assert_eq!(serde_json::to_value(only).expect("JSON"), whole);
    }

    #[test]
    fn what_is_neither_is_refused() {
        let with = |member: &str, value: Value| {
            let mut only = json!({ "self": true, "agents": [], "tags": [], "instance_scoped": [], "template_scoped": [] });
            only[member] = value;
            only
        };
        for wrong in [json!("any"), json!("self"), json!([]), json!({}), json!({ "all": true }), with("self", json!("yes")), with("all", json!(true)), with("agents", json!("all"))] {
            assert!(read(wrong.clone()).is_err(), "{wrong}");
        }
        // Every member is required.
        for member in ["self", "agents", "tags", "instance_scoped", "template_scoped"] {
            let mut only = with("self", json!(true));
            only.as_object_mut().expect("an object").remove(member);
            assert!(read(only).is_err(), "{member}");
        }
        // An agent has no name here.
        for named in [with("agents", json!([{ "name": "helper" }])), with("agents", json!([{ "template": "9f2c", "index": 2, "name": "helper" }])), with("instance_scoped", json!([{ "template": "77aa", "owner": { "name": "helper" } }]))] {
            assert!(read(named.clone()).expect_err("refused").contains("never given by name"), "{named}");
        }
    }
}
