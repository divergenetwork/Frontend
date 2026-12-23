//! `POST /register`: the registration, once, and what the tool asks of
//! the civilization.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use diverge_sdk::container_proxy::inside::register::request::Request;
use diverge_sdk::container_proxy::inside::register::response::Response;
use diverge_sdk::civilization::key;
use diverge_sdk::shared::containers::request::Which;
use diverge_sdk::shared::permission::{Grant, tools};
use serde_json::{Value, json};

use crate::arguments::Arguments;
use crate::state::{Own, Shared};

/// What the tool asks of the civilization, over the tools its arguments
/// reach and no other:
///
/// - **`frontend`**, which is how its browser is served a tool's
///   frontend.
/// - **`get` and `list`**, which is how `list_frontends` answers, and
///   how a tab says what it is connected to.
fn permissions(arguments: &Arguments) -> Vec<Grant> {
    vec![Grant::Tools(tools::Permission::Over { actions: vec![tools::Over::Frontend, tools::Over::Get, tools::Over::List], within: arguments.tools() })]
}

/// The agent a registration says this Frontend is of: its tabs are one
/// agent's, and so is what they are signed in to. Its image's scope is
/// `instance`, so the civilization registers every Frontend with an agent as
/// its owner, and the other arm is never taken: it is there because
/// the owner is read from a value that has other shapes.
fn agent(request: &Request) -> Result<key::Agent, String> {
    match &request.which {
        Which::Owner(key::Owner::Agent(agent)) => Ok(agent.clone()),
        _ => Err("Frontend is one agent's own, and this registration names no agent as its owner".to_string()),
    }
}

/// `POST /register`. The rules:
///
/// 1. Arguments that are not [`Arguments`] are `400`, with why: this
///    is the only check of them there is, and what it says is what a
///    person reads as the tool's start error.
/// 2. A registration that names no agent as its owner is `400`: see
///    [`agent`].
/// 3. A second registration is `409`, whatever it carries.
/// 4. Otherwise `200`, with [`permissions`]. A tool declares no
///    tools.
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
        let arguments: Arguments = serde_json::from_value(json!({ "tools": { "any_tags": ["frontends"] } })).expect("the arguments");
        assert_eq!(serde_json::to_value(permissions(&arguments)).expect("the grants are JSON"), json!([{ "tools": { "actions": ["frontend", "get", "list"], "within": { "any_tags": ["frontends"] } } }]));
    }

    fn registration(which: Value) -> Request {
        let mut request = json!({ "arguments": {}, "template": "77aa", "image": { "digest": "sha256:0000000000000000000000000000000000000000000000000000000000000000", "references": [] }, "kind": "tool" });
        request.as_object_mut().expect("an object").extend(which.as_object().expect("an object").clone());
        serde_json::from_value(request).expect("a registration")
    }

    #[test]
    fn a_frontend_is_one_agents_own() {
        let helper = json!({ "template": "9f2c", "index": 2, "name": "helper" });
        let agent = agent(&registration(json!({ "owner": { "agent": helper } }))).expect("an agent's");
        assert_eq!((agent.template.as_str(), agent.index, agent.name.as_deref()), ("9f2c", 2, Some("helper")));
        assert!(super::agent(&registration(json!({ "owner": "template" }))).is_err());
    }
}
