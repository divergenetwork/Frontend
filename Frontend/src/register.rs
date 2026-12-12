//! `POST /register`: the registration, once, and what the tool asks of
//! the daemon.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use diverge_sdk::container_proxy::inside::register::request::Request;
use diverge_sdk::container_proxy::inside::register::response::Response;
use diverge_sdk::daemon::key;
use diverge_sdk::shared::containers::request::Which;
use diverge_sdk::shared::permission::{Grant, dependency_tools, standalone_tools};
use serde_json::{Value, json};

use crate::arguments::Arguments;
use crate::state::{Own, Shared};

/// What the tool asks of the daemon, over the tools its arguments
/// reach and no other, of each kind:
///
/// - **`frontend`**, which is how its browser is served a tool's
///   frontend.
/// - **`get` and `list`**, which is how `list_frontends` answers, and
///   how a tab says what it is connected to.
fn permissions(arguments: &Arguments) -> Vec<Grant> {
    vec![
        Grant::DependencyTools(dependency_tools::Permission::Over { actions: vec![dependency_tools::Over::Frontend, dependency_tools::Over::Get, dependency_tools::Over::List], within: arguments.dependency_tools() }),
        Grant::StandaloneTools(standalone_tools::Permission::Over { actions: vec![standalone_tools::Over::Frontend, standalone_tools::Over::Get, standalone_tools::Over::List], within: arguments.standalone_tools() }),
    ]
}

/// The agent a registration says this Frontend is of. A Frontend is an
/// agent's dependency tool of scope `instance`, and nothing else: its
/// tabs are one agent's, and so is what they are signed in to.
fn agent(request: &Request) -> Result<key::Agent, String> {
    match &request.which {
        Which::Owner(key::Owner::Agent(agent)) => Ok(agent.clone()),
        Which::Owner(key::Owner::Template) => Err("Frontend is one agent's, and this one is its template's: declare it with the scope `instance`".to_string()),
        Which::Index(_) => Err("Frontend is one agent's dependency tool, and this one is a standalone tool: an agent declares it, with the scope `instance`".to_string()),
    }
}

/// `POST /register`. The rules:
///
/// 1. Arguments that are not [`Arguments`] are `400`, with why: this
///    is the only check of them there is, and what it says is what a
///    person reads as the tool's start error.
/// 2. A tool that is not one agent's dependency tool is `400`: see
///    [`agent`].
/// 3. A second registration is `409`, whatever it carries.
/// 4. Otherwise `200`, with [`permissions`]. A tool declares no
///    dependencies.
pub async fn register(State(state): State<Shared>, Json(request): Json<Request>) -> Result<(StatusCode, Json<Response>), (StatusCode, Json<Value>)> {
    // Rule 1.
    let arguments = serde_json::from_value::<Arguments>(request.arguments.clone()).map_err(|error| (StatusCode::BAD_REQUEST, Json(json!({ "kind": "arguments", "error": error.to_string() }))))?;
    // Rule 2.
    let agent = agent(&request).map_err(|why| (StatusCode::BAD_REQUEST, Json(json!({ "kind": "owner", "error": why }))))?;
    let permissions = permissions(&arguments);
    // Rule 3.
    if state.own.set(Own { agent, template: request.template.clone() }).is_err() {
        return Err((StatusCode::CONFLICT, Json(json!({ "kind": "registered", "error": "already registered, and it never changes" }))));
    }
    // Rule 4.
    Ok((StatusCode::OK, Json(Response { dependencies: Vec::new(), permissions })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tool_asks_for_the_frontends_its_arguments_reach_and_to_find_them() {
        let arguments: Arguments = serde_json::from_value(json!({ "dependency_tools": { "any_tags": ["frontends"] }, "standalone_tools": { "tools": [] } })).expect("the arguments");
        assert_eq!(
            serde_json::to_value(permissions(&arguments)).expect("the grants are JSON"),
            json!([
                { "dependency_tools": { "actions": ["frontend", "get", "list"], "within": { "any_tags": ["frontends"] } } },
                { "standalone_tools": { "actions": ["frontend", "get", "list"], "within": { "tools": [] } } }
            ])
        );
    }

    fn registration(which: Value) -> Request {
        let mut request = json!({ "arguments": {}, "template": "77aa", "image": { "digest": "sha256:0000000000000000000000000000000000000000000000000000000000000000", "references": [] }, "kind": "dependency_tool" });
        request.as_object_mut().expect("an object").extend(which.as_object().expect("an object").clone());
        serde_json::from_value(request).expect("a registration")
    }

    #[test]
    fn a_frontend_is_one_agents_dependency_tool() {
        let helper = json!({ "template": "9f2c", "index": 2, "name": "helper" });
        let agent = agent(&registration(json!({ "owner": { "agent": helper } }))).expect("an agent's");
        assert_eq!((agent.template.as_str(), agent.index, agent.name.as_deref()), ("9f2c", 2, Some("helper")));
        assert!(super::agent(&registration(json!({ "owner": "template" }))).expect_err("its template's").contains("scope `instance`"));
        assert!(super::agent(&registration(json!({ "index": 0 }))).expect_err("standalone").contains("standalone tool"));
    }
}
