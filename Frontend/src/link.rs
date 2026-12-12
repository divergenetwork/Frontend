//! A tool whose frontend may be opened, as a Diverge link names it.
//!
//! The rules:
//!
//! 1. **A frontend is named by its link**, the one a request carries:
//!    `diverge://dependency-tools/<template>/<agent template>/<agent
//!    index>/frontend` for a tool that is one agent's,
//!    `diverge://dependency-tools/<template>/frontend` for one that is
//!    its template's, and
//!    `diverge://standalone-tools/<template>/<index>/frontend`.
//! 2. **Nothing else is a frontend's link**: not another tab of a
//!    tool, and not an agent, an account or a connected tool, which
//!    have no frontend to open here.
//! 3. **A link names no daemon.** It is read against the daemon this
//!    tool is on.
//! 4. **A tool is named once and for all**, by its template and what
//!    it is of, and never by a name.

use diverge_sdk::daemon::link::{self, Link, Tab, Target};
use diverge_sdk::daemon::reference;
use serde_json::{Value, json};

/// A tool whose frontend may be opened: rule 4.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Tool {
    /// A dependency tool: its template, and the agent it is of, by
    /// that agent's template and index, or none where it is its
    /// template's.
    Dependency {
        /// The dependency template, by id.
        template: String,
        /// The agent it is of.
        agent: Option<(String, u64)>,
    },
    /// A standalone tool: its template, and which of its template's it
    /// is.
    Standalone {
        /// The template, by id.
        template: String,
        /// Its number among its template's.
        index: u64,
    },
}

impl Tool {
    /// The tool a link names: rules 1 and 2.
    pub fn read(text: &str) -> Result<Tool, String> {
        let link: Link = text.trim().parse().map_err(|error| format!("`{text}` is no Diverge link: {error}. A frontend's link is as `diverge://dependency-tools/<template>/<agent template>/<agent index>/frontend`"))?;
        let tool = match link.target {
            Target::DependencyTool { template, agent } => Tool::Dependency { template, agent: agent.map(|agent| (agent.template, agent.index)) },
            Target::StandaloneTool { template, index } => Tool::Standalone { template, index },
            other => return Err(format!("that link is to one of the daemon's `{}`, which has no frontend this tool opens: only a dependency tool's and a standalone tool's are", other.family())),
        };
        if link.tab != Tab::Frontend {
            return Err(format!("that link is to the tool's `{}`, and this opens frontends: a frontend's link ends in `/frontend`", link.tab.name()));
        }
        Ok(tool)
    }

    /// Its link, as text: rule 1.
    pub fn link(&self) -> String {
        let target = match self.clone() {
            Tool::Dependency { template, agent } => Target::DependencyTool { template, agent: agent.map(|(template, index)| link::Agent { template, index }) },
            Tool::Standalone { template, index } => Target::StandaloneTool { template, index },
        };
        // Both kinds have a frontend tab, so there is a link.
        Link::new(target, Tab::Frontend).map(|link| link.to_string()).unwrap_or_default()
    }

    /// It, as the daemon's requests name a dependency tool.
    pub fn dependency(&self) -> Option<reference::Dependency> {
        match self.clone() {
            Tool::Dependency { template, agent } => Some(reference::Dependency {
                template,
                owner: match agent {
                    Some((template, index)) => reference::Owner::Agent(reference::Agent::TemplateIndex { template, index }),
                    None => reference::Owner::Template,
                },
            }),
            Tool::Standalone { .. } => None,
        }
    }

    /// It, as the daemon's requests name a standalone tool.
    pub fn standalone(&self) -> Option<reference::Tool> {
        match self.clone() {
            Tool::Standalone { template, index } => Some(reference::Tool::TemplateIndex { template, index }),
            Tool::Dependency { .. } => None,
        }
    }

    /// It, as a tab says what it is connected to.
    pub fn said(&self) -> Value {
        match self {
            Tool::Dependency { template, agent: Some((agent, index)) } => json!({ "kind": "dependency_tool", "template": template, "agent": { "template": agent, "index": index } }),
            Tool::Dependency { template, agent: None } => json!({ "kind": "dependency_tool", "template": template }),
            Tool::Standalone { template, index } => json!({ "kind": "standalone_tool", "template": template, "index": index }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frontend_is_named_by_its_link() {
        let own = Tool::Dependency { template: "77aa".to_string(), agent: Some(("9f2c".to_string(), 3)) };
        let shared = Tool::Dependency { template: "77aa".to_string(), agent: None };
        let standalone = Tool::Standalone { template: "66cc".to_string(), index: 0 };
        // Rule 1: read, and written back as it was.
        for (text, tool) in [("diverge://dependency-tools/77aa/9f2c/3/frontend", &own), ("diverge://dependency-tools/77aa/frontend", &shared), ("diverge://standalone-tools/66cc/0/frontend", &standalone)] {
            assert_eq!((Tool::read(text).as_ref(), tool.link().as_str()), (Ok(tool), text));
        }
        // Space around one is not part of it.
        assert_eq!(Tool::read("  diverge://standalone-tools/66cc/0/frontend\n"), Ok(standalone.clone()));
        // As the daemon's requests name them.
        assert_eq!(serde_json::to_value(own.dependency()).expect("JSON"), json!({ "template": "77aa", "owner": { "agent": { "template": "9f2c", "index": 3 } } }));
        assert_eq!(serde_json::to_value(shared.dependency()).expect("JSON"), json!({ "template": "77aa", "owner": "template" }));
        assert_eq!(serde_json::to_value(standalone.standalone()).expect("JSON"), json!({ "template": "66cc", "index": 0 }));
        assert_eq!((own.standalone(), standalone.dependency()), (None, None));
        // As a tab says them.
        assert_eq!(own.said(), json!({ "kind": "dependency_tool", "template": "77aa", "agent": { "template": "9f2c", "index": 3 } }));
        assert_eq!(standalone.said(), json!({ "kind": "standalone_tool", "template": "66cc", "index": 0 }));
    }

    #[test]
    fn nothing_else_is_a_frontends_link() {
        // Rule 2.
        assert!(Tool::read("diverge://dependency-tools/77aa/9f2c/3/logs").expect_err("another tab").contains("is to the tool's `logs`"));
        assert!(Tool::read("diverge://agents/9f2c/3/logs").expect_err("an agent").contains("has no frontend this tool opens"));
        assert!(Tool::read("https://x.com/home").expect_err("no link").contains("is no Diverge link"));
        assert!(Tool::read("").is_err());
    }
}
