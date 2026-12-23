---
{
  "type": "tool",
  "name": "frontend",
  "description": "A tool an agent uses other tools' frontends with: a browser of its own, read as text or as an image, clicked and typed in.",
  "schema": {
    "$schema": "https://json-schema.org/draft/2020-12/schema",
    "title": "Arguments",
    "description": "Which tools' frontends the agent may open. Whoever may open a tool's\nfrontend may do whatever a person could do there, so this is what\nthe agent is trusted with.",
    "type": "object",
    "properties": {
      "tools": {
        "description": "The tools whose frontends the agent may open. One of: the word\n`\"any\"`, every one; a list, `{\"tools\": [{\"template\": \"…\",\n\"owner\": {\"agent\": {\"template\": \"…\", \"index\": 0}}}]}`, exactly\nthose, where an `owner` is one agent or the word `\"template\"`;\nor tags, `{\"any_tags\": [\"frontends\"]}`, those that carry them. A\nlist of none, `{\"tools\": []}`, is no tool. Required: nothing is\nallowed by leaving it out.",
        "$ref": "#/$defs/Reach_ToolsListed"
      }
    },
    "additionalProperties": false,
    "required": [
      "tools"
    ],
    "examples": [
      {
        "tools": "any"
      }
    ],
    "$defs": {
      "Reach_ToolsListed": {
        "anyOf": [
          {
            "type": "string",
            "const": "any"
          },
          {
            "$ref": "#/$defs/ToolsListed"
          },
          {
            "$ref": "#/$defs/Tags"
          }
        ]
      },
      "ToolsListed": {
        "description": "Exactly the tools listed, as a grant's `within` names them: the\nobject `{\"tools\":[…]}`, one member and no other, so that it\ndecodes as neither the word `\"any\"` nor a tags test. Each is a\n[`Key`]: the tool's template and whose the tool is.\nIt reaches those and no other, whatever their tags, judged at every\nrequest; one that does not exist, or no longer does, is reached by\nnothing. An empty list reaches nothing. See\n[`Reach`](crate::shared::permission::Reach).",
        "type": "object",
        "properties": {
          "tools": {
            "description": "The tools reached.",
            "type": "array",
            "items": {
              "$ref": "#/$defs/ToolKey"
            }
          }
        },
        "additionalProperties": false,
        "required": [
          "tools"
        ]
      },
      "ToolKey": {
        "description": "One tool a grant reaches, by what names it once and for\nall on the civilization that holds it: the tool template it is made\nfrom, and whose it is. One JSON object,\n`{\"template\":…,\"owner\":…}`. No other member decodes.",
        "type": "object",
        "properties": {
          "template": {
            "description": "The tool template, by id.",
            "type": "string"
          },
          "owner": {
            "description": "Whose the tool is: see [`Owner`].",
            "$ref": "#/$defs/ToolKeyOwner"
          }
        },
        "additionalProperties": false,
        "required": [
          "template",
          "owner"
        ]
      },
      "ToolKeyOwner": {
        "description": "Whose a listed tool is: the one agent it is for, or\nnobody in particular. Externally tagged on the wire, snake case:\n`{\"agent\":{\"template\":…,\"index\":…}}`, or the string `\"template\"`. An\nagent is named by its template and index and never by its name,\nwhich may be given again. A tool another civilization runs has no form\nhere: no list names one.",
        "oneOf": [
          {
            "description": "The one agent, once and for all: a tool's whose\ntemplate's image's `scope` is `instance`.",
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
            "description": "Nobody in particular: a tool's whose template's image's\n`scope` is `template`.",
            "type": "string",
            "const": "template"
          }
        ]
      },
      "Key": {
        "description": "One agent a grant reaches, by what names it once and for all on the\ncivilization that holds it: the template it was made from and its number\namong every agent that civilization ever made from that template. The\npair is given to nothing else ever, so a listed agent that is\ndeleted is reached by nothing after. No name is carried: a name is\noptional and may be given again, and a grant must not come to reach\nanother agent by one being renamed. No other member decodes.",
        "type": "object",
        "properties": {
          "template": {
            "description": "The template the agent was made from, by id.",
            "type": "string"
          },
          "index": {
            "description": "The agent's number among all agents the civilization ever made from\nthat template.",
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
        "description": "Which of a kind a grant reaches, by their tags: those carrying\nevery one of `all_tags` and any one of `any_tags`. A member that\nis empty is absent, and passes everything; both empty is every one\nof the kind, which `\"any\"` says more plainly. Read as a TEST, as\nthe civilization reads a `within`: a thing passes when it passes every\nmember given. The two words are the ones every list filter of the\ncivilization's already has, so a grant here and a grant of the civilization's\nread tags the same way. No other member decodes: a `within` that\nnamed something beside its tags would otherwise read as no tags at\nall, which is everything, and a grant must never widen by being\nmisread. Naming records is the other form of a\n[`Reach`](super::Reach), and is never written with this one.",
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
      }
    }
  },
  "memory": 1342177280,
  "disk": 1073741824,
  "mode": "lazy",
  "scope": "instance",
  "frontend": true
}
---
# Frontend

A browser for an agent, for other tools' frontends.

A tool's **frontend** is its own website, made for a person: a page to
set it up at, to sign in at, to watch it. An agent has no browser, so
it cannot open one. With this tool it can: it opens a tab on a
frontend, reads the page as text or sees it as an image, and clicks
and types in it, as a person would.

It is for any frontend: an ordinary page of buttons and fields, and a
page that shows a remote desktop, which the agent reads by screenshot
and acts on by pointing.

## Setting it up

Say which tools' frontends the agent may open, in `tools`, make the
tool's template, and give it to the agent:

```bash
diverge run tools templates create '{
  "image": {"digest": "sha256:<this image's digest>",
            "references": [{"registry": "registry.diverge.network", "name": "diverge/frontend"}]},
  "extra_memory": 0,
  "extra_disk": 0,
  "arguments": {"tools": "any"}
}'
# {"created":"<tool template id>"}
diverge run agents edit '{"agent":{"name":"<agent>"},"patch":[{"op":"add","path":"/tools/<tool template id>","value":{}}]}'
```

`tools` is the one argument, and it is required:

| `tools` | the frontends the agent may open |
|---|---|
| `"any"` | every tool's |
| `{"tools": [{"template": "…", "owner": "template"}, {"template": "…", "owner": {"agent": {"template": "…", "index": 0}}}]}` | exactly the tools listed |
| `{"any_tags": ["…"]}`, `{"all_tags": ["…"]}`, or both | the tools that carry those tags |
| `{"tools": []}` | none |

- **This is what the agent is trusted with.** Whoever may open a
  tool's frontend may do whatever a person could do there. The agent
  may open every frontend `tools` reaches, whether or not it has that
  tool itself.
- **Each agent has a Frontend of its own**, with its own tabs.
- **It has 1.25 GiB of memory.** The browser takes about 300 MiB
  while any tab is open, an ordinary page some tens more, and a page
  that shows a remote desktop about a hundred. For an agent that
  keeps many tabs open, make the template with `extra_memory`.

## What an agent does with it

An agent sees each tool as `frontend_<name>`.

| tabs | |
|---|---|
| `list_frontends` | the tools whose frontends it may open, each with its link |
| `open_frontend` | opens a tab on a frontend |
| `list_tabs` | the open tabs |
| `close_tab` | closes a tab |
| `get_memory` | what each tab, the browser and the container hold |

| seeing a page | |
|---|---|
| `take_snapshot` | the page as text: what it says, and what can be acted on |
| `take_screenshot` | the page as an image |
| `zoom` | a part of the page as a larger image |

| acting on a page | |
|---|---|
| `click`, `fill`, `fill_form` | clicks an element, or sets one or several fields |
| `type_text`, `press_key` | types, or presses a key or a chord such as `Control+V` |
| `click_at`, `drag_at`, `scroll_at` | clicks, drags or scrolls at a point |
| `navigate` | goes to another page of the same frontend, back, forward, or reloads |
| `wait_for` | waits for the page to say a text |
| `handle_dialog` | answers an alert, a confirm or a prompt |

- **A frontend is named by its link**, as a request from a tool
  carries one: `diverge://tools/<template>/<agent template>/<agent
  index>/frontend` for a tool that is one agent's, and
  `diverge://tools/<template>/frontend` for one that is shared.
- **One tab is one frontend**, and it stays open until the agent
  closes it. While a tab is open, the tool behind it may be kept
  running.
- **A remote desktop needs an agent that can see images.** What is
  inside one is not text.

## What a page can reach

- **Its own frontend, and nothing else.** A page cannot reach another
  tab's frontend, another tool, the internet, the civilization, or anything
  else in the container. What a tab keeps, such as cookies, is gone
  when it is closed.
- **The frontend is told the agent's Frontend is asking.** A frontend
  that serves only people may refuse it.
- **A page may copy, and may not read what was copied.** What is on
  the clipboard is pasted only by the agent.
- **The agent runs no script in a page.** It clicks, types and reads,
  and nothing else.

## Watching it

The tool has a frontend of its own, for you: it shows what the agent
does with its tabs, as it does it. Open it from the tool's frontend
tab in the Diverge viewer.

- **You see** the tabs, one tab's page as the agent's browser shows
  it, where the agent last put the pointer, and each thing it does.
- **It is for watching only.** Nothing you do there reaches a page.
- **What the agent types is shown by its length**, never as itself.
  The page is shown as it is, so what a page displays of it is seen.
- **Whoever may open this frontend sees every frontend the agent
  opens.** Grant it with that in mind.
- **Nothing is recorded.** A watcher who arrives late sees the last
  hundred things done.

## What it does not do

- **It does not browse the web.** A tab reaches one tool's frontend.
- **It does not download or upload a file.**
- **It does not open a second window.** A page that tries opens none,
  and the agent is told.
- **It does not sign in for a person.** What is only a person's to
  give is still theirs to give.

## What it is allowed to do

It asks to open, read and list the tools `tools` reaches, and nothing
else.

## What it keeps

Nothing. Stopped, it has no tabs, and a frontend is opened again.

## If it does not work

| what the agent is told | why | what to do |
|---|---|---|
| The tool may not open that frontend | `tools` does not reach it | Make the template with a `tools` that does |
| The tool's image declares no frontend | That tool has none | Nothing: it has no page to open |
| The link is no frontend's | It is a link of another kind, or one written for an older Diverge | Use the link `list_frontends` gives |
| A tab is refused for memory | The container is full | Close a tab, or make the template with more `extra_memory` |

Source: [github.com/divergenetwork/Frontend](https://github.com/divergenetwork/Frontend).
