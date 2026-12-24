//! A tool whose frontend may be opened, as a Diverge link names it.
//!
//! The rules:
//!
//! 1. **A frontend is named by its link**, the one a request carries:
//!    `diverge://tools/<template>/<agent template>/<agent
//!    index>/frontend` for a tool that is one agent's, and
//!    `diverge://tools/<template>/frontend` for one that is nobody's
//!    in particular.
//! 2. **Nothing else is a frontend's link**: not another tab of a
//!    tool, and not an agent, an account or another civilization's tool,
//!    which have no frontend to open here.
//! 3. **A link names no civilization.** It is read against the civilization this
//!    tool is on.
//! 4. **A tool is named once and for all**, by its template and whose
//!    it is, and never by a name.

use diverge_sdk::civilization::link::{self, Link, Tab, Target};
use diverge_sdk::civilization::reference;
use serde_json::{Value, json};

/// A tool whose frontend may be opened: rule 4.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Tool {
    /// Its tool template, by id.
    pub template: String,
    /// The agent it is of, by that agent's template and index, or none
    /// where it is nobody's in particular.
    pub agent: Option<(String, u64)>,
}

impl Tool {
    /// The tool a link names: rules 1 and 2.
    pub fn read(text: &str) -> Result<Tool, String> {
        let link: Link = text.trim().parse().map_err(|error| format!("`{text}` is no Diverge link: {error}. A frontend's link is as `diverge://tools/<template>/<agent template>/<agent index>/frontend`"))?;
        let tool = match link.target {
            Target::Tool { template, agent } => Tool { template, agent: agent.map(|agent| (agent.template, agent.index)) },
            other => return Err(format!("that link is to one of the civilization's `{}`, which has no frontend this tool opens: only a tool of this civilization's has", other.family())),
        };
        if link.tab != Tab::Frontend {
            return Err(format!("that link is to the tool's `{}`, and this opens frontends: a frontend's link ends in `/frontend`", link.tab.name()));
        }
        Ok(tool)
    }

    /// Its link, as text: rule 1.
    pub fn link(&self) -> String {
        let target = Target::Tool { template: self.template.clone(), agent: self.agent.clone().map(|(template, index)| link::Agent { template, index }) };
        // A tool has a frontend tab, so there is a link.
        Link::new(target, Tab::Frontend).map(|link| link.to_string()).unwrap_or_default()
    }

    /// It, as the civilization's requests name a tool.
    pub fn reference(&self) -> reference::Tool {
        reference::Tool {
            template: self.template.clone(),
            owner: match self.agent.clone() {
                Some((template, index)) => reference::Owner::Agent(reference::Agent::TemplateIndex { template, index }),
                None => reference::Owner::Template,
            },
        }
    }

    /// It, as a tab says what it is connected to.
    pub fn said(&self) -> Value {
        match &self.agent {
            Some((agent, index)) => json!({ "template": self.template, "agent": { "template": agent, "index": index } }),
            None => json!({ "template": self.template }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frontend_is_named_by_its_link() {
        let own = Tool { template: "77aa".to_string(), agent: Some(("9f2c".to_string(), 3)) };
        let shared = Tool { template: "77aa".to_string(), agent: None };
        // Rule 1: read, and written back as it was.
        for (text, tool) in [("diverge://tools/77aa/9f2c/3/frontend", &own), ("diverge://tools/77aa/frontend", &shared)] {
            assert_eq!((Tool::read(text).as_ref(), tool.link().as_str()), (Ok(tool), text));
        }
        // Space around one is not part of it.
        assert_eq!(Tool::read("  diverge://tools/77aa/frontend\n"), Ok(shared.clone()));
        // As the civilization's requests name them.
        assert_eq!(serde_json::to_value(own.reference()).expect("JSON"), json!({ "template": "77aa", "owner": { "agent": { "template": "9f2c", "index": 3 } } }));
        assert_eq!(serde_json::to_value(shared.reference()).expect("JSON"), json!({ "template": "77aa", "owner": "template" }));
        // As a tab says them.
        assert_eq!(own.said(), json!({ "template": "77aa", "agent": { "template": "9f2c", "index": 3 } }));
        assert_eq!(shared.said(), json!({ "template": "77aa" }));
    }

    #[test]
    fn nothing_else_is_a_frontends_link() {
        // Rule 2.
        assert!(Tool::read("diverge://tools/77aa/9f2c/3/logs").expect_err("another tab").contains("is to the tool's `logs`"));
        assert!(Tool::read("diverge://agents/9f2c/3/logs").expect_err("an agent").contains("has no frontend this tool opens"));
        // The links there were before, to the two kinds of tool there were, are none now.
        assert!(Tool::read("diverge://dependency-tools/77aa/frontend").is_err());
        assert!(Tool::read("diverge://standalone-tools/66cc/0/frontend").is_err());
        assert!(Tool::read("https://x.com/home").expect_err("no link").contains("is no Diverge link"));
        assert!(Tool::read("").is_err());
    }
}
