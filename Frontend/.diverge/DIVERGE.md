---
{
  "type": "tool",
  "name": "frontend",
  "description": "A tool an agent uses other tools' frontends with: a browser of its own, read as text or as an image, clicked and typed in.",
  "schema": {
    "$schema": "https://json-schema.org/draft/2020-12/schema",
    "title": "Arguments",
    "description": "The arguments a Frontend is made with: which tools' frontends its\nagent may open. Both are required, and nothing else is taken.\n\nWhoever may open a tool's frontend may do whatever a person could\ndo there, so these are what the agent is trusted with.",
    "type": "object",
    "properties": {
      "dependency_tools": {
        "description": "The dependency tools whose frontends the agent may open. One\nof: the word `\"any\"`, every one; a list, `{\"tools\":\n[{\"template\": \"…\", \"owner\": {\"agent\": {\"template\": \"…\",\n\"index\": 0}}}]}`, exactly those, where an `owner` is one agent\nor the word `\"template\"`; or tags, `{\"any_tags\":\n[\"frontends\"]}`, those that carry them. A list of none,\n`{\"tools\": []}`, is no dependency tool.",
        "$ref": "#/$defs/Reach_DependencyToolsListed"
      },
      "standalone_tools": {
        "description": "The standalone tools whose frontends the agent may open. One\nof: the word `\"any\"`, every one; a list, `{\"tools\":\n[{\"template\": \"…\", \"index\": 0}]}`, exactly those; or tags,\n`{\"any_tags\": [\"frontends\"]}`. A list of none, `{\"tools\": []}`,\nis no standalone tool.",
        "$ref": "#/$defs/Reach_StandaloneToolsListed"
      }
    },
    "additionalProperties": false,
    "required": [
      "dependency_tools",
      "standalone_tools"
    ],
    "examples": [
      {
        "dependency_tools": "any",
        "standalone_tools": {
          "tools": []
        }
      }
    ],
    "$defs": {
      "Reach_DependencyToolsListed": {
        "anyOf": [
          {
            "type": "string",
            "const": "any"
          },
          {
            "$ref": "#/$defs/DependencyToolsListed"
          },
          {
            "$ref": "#/$defs/Tags"
          }
        ]
      },
      "DependencyToolsListed": {
        "description": "Exactly the dependency tools listed, as a grant's `within` names them: the\nobject `{\"tools\":[…]}`, one member and no other, so that it\ndecodes as neither the word `\"any\"` nor a tags test. Each is a [`Key`]: the dependency template and whose the tool is.\nIt reaches those and no other, whatever their tags, judged at every\nrequest; one that does not exist, or no longer does, is reached by\nnothing. An empty list reaches nothing. See\n[`Reach`](crate::shared::permission::Reach).",
        "type": "object",
        "properties": {
          "tools": {
            "description": "The dependency tools reached.",
            "type": "array",
            "items": {
              "$ref": "#/$defs/DependencyToolKey"
            }
          }
        },
        "additionalProperties": false,
        "required": [
          "tools"
        ]
      },
      "DependencyToolKey": {
        "description": "One dependency tool a grant reaches, by what names it once and for\nall on the daemon that holds it: the dependency template it runs\nfrom, and whose it is. One JSON object,\n`{\"template\":…,\"owner\":…}`. No other member decodes.",
        "type": "object",
        "properties": {
          "template": {
            "description": "The dependency template, by id.",
            "type": "string"
          },
          "owner": {
            "description": "Whose the tool is: see [`Owner`].",
            "$ref": "#/$defs/DependencyToolKeyOwner"
          }
        },
        "additionalProperties": false,
        "required": [
          "template",
          "owner"
        ]
      },
      "DependencyToolKeyOwner": {
        "description": "Whose a listed dependency tool is: the one agent it is for, or\nnobody in particular. Externally tagged on the wire, snake case:\n`{\"agent\":{\"template\":…,\"index\":…}}`, or the string `\"template\"`. An\nagent is named by its template and index and never by its name,\nwhich may be given again.",
        "oneOf": [
          {
            "description": "The one agent, once and for all: a tool's whose\ntemplate's `scope` is `instance`.",
            "type": "object",
            "properties": {
              "agent": {
                "$ref": "#/$defs/Key"
              }
            },
            "required": [
              "agent"
            ],
            "additionalProperties": false
          },
          {
            "description": "Every agent that declares the template: a tool's whose\ntemplate's `scope` is `template`.",
            "type": "string",
            "const": "template"
          }
        ]
      },
      "Key": {
        "description": "One agent a grant reaches, by what names it once and for all on the\ndaemon that holds it: the template it was made from and its number\namong every agent that daemon ever made from that template. The\npair is given to nothing else ever, so a listed agent that is\ndeleted is reached by nothing after. No name is carried: a name is\noptional and may be given again, and a grant must not come to reach\nanother agent by one being renamed. No other member decodes.",
        "type": "object",
        "properties": {
          "template": {
            "description": "The template the agent was made from, by id.",
            "type": "string"
          },
          "index": {
            "description": "The agent's number among all agents the daemon ever made from\nthat template.",
            "type": "integer",
            "format": "uint64",
            "minimum": 0
          }
        },
        "additionalProperties": false,
        "required": [
          "template",
          "index"
        ]
      },
      "Tags": {
        "description": "Which of a kind a grant reaches, by their tags: those carrying\nevery one of `all_tags` and any one of `any_tags`. A member that\nis empty is absent, and passes everything; both empty is every one\nof the kind, which `\"any\"` says more plainly. Read as a TEST, as\nthe daemon reads a `within`: a thing passes when it passes every\nmember given. The two words are the ones every list filter of the\ndaemon's already has, so a grant here and a grant of the daemon's\nread tags the same way. No other member decodes: a `within` that\nnamed something beside its tags would otherwise read as no tags at\nall, which is everything, and a grant must never widen by being\nmisread. Naming records is the other form of a\n[`Reach`](super::Reach), and is never written with this one.",
        "type": "object",
        "properties": {
          "all_tags": {
            "description": "Every one of these among the thing's tags. Absent when empty,\nand then any tags.",
            "type": "array",
            "items": {
              "type": "string"
            }
          },
          "any_tags": {
            "description": "Any one of these among the thing's tags; with `all_tags`, both\nhold. Absent when empty, and then any tags.",
            "type": "array",
            "items": {
              "type": "string"
            }
          }
        },
        "additionalProperties": false
      },
      "Reach_StandaloneToolsListed": {
        "anyOf": [
          {
            "type": "string",
            "const": "any"
          },
          {
            "$ref": "#/$defs/StandaloneToolsListed"
          },
          {
            "$ref": "#/$defs/Tags"
          }
        ]
      },
      "StandaloneToolsListed": {
        "description": "Exactly the standalone tools listed, as a grant's `within` names them: the\nobject `{\"tools\":[…]}`, one member and no other, so that it\ndecodes as neither the word `\"any\"` nor a tags test. Each is a [`Key`]: the template and index that are one tool's on the daemon holding it.\nIt reaches those and no other, whatever their tags, judged at every\nrequest; one that does not exist, or no longer does, is reached by\nnothing. An empty list reaches nothing. See\n[`Reach`](crate::shared::permission::Reach).",
        "type": "object",
        "properties": {
          "tools": {
            "description": "The standalone tools reached.",
            "type": "array",
            "items": {
              "$ref": "#/$defs/StandaloneToolKey"
            }
          }
        },
        "additionalProperties": false,
        "required": [
          "tools"
        ]
      },
      "StandaloneToolKey": {
        "description": "One standalone tool a grant reaches, by what names it once and for\nall on the daemon that holds it: the template it was made from and\nits number among every tool that daemon ever made from that\ntemplate. The pair is given to nothing else ever, so a listed tool\nthat is deleted is reached by nothing after. No name is carried: a\nname is optional and may be given again, and a grant must not come\nto reach another tool by one being renamed. No other member\ndecodes.",
        "type": "object",
        "properties": {
          "template": {
            "description": "The template the tool was made from, by id.",
            "type": "string"
          },
          "index": {
            "description": "The tool's number among all tools the daemon ever made from\nthat template.",
            "type": "integer",
            "format": "uint64",
            "minimum": 0
          }
        },
        "additionalProperties": false,
        "required": [
          "template",
          "index"
        ]
      }
    }
  },
  "memory": 1342177280,
  "disk": 1073741824,
  "mode": "lazy",
  "scope": "instance"
}
---

# Frontend

The tool an agent uses other tools' frontends with. It is being built:
this document says the rest when it is.

| | |
|---|---|
| **Source** | [github.com/divergenetwork/Frontend](https://github.com/divergenetwork/Frontend) |
| **Image** | [`registry.diverge.network/diverge/frontend`](https://diverge.network/registry/diverge/frontend) |
