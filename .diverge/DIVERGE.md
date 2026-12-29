---
{
  "type": "tool",
  "name": "frontend",
  "description": "A tool an agent uses other tools' frontends with: a browser of its own, read as text or as an image, clicked and typed in.",
  "schema": {
    "$schema": "https://json-schema.org/draft/2020-12/schema",
    "title": "Arguments",
    "description": "Which tools' frontends the agent may open.",
    "type": "object",
    "properties": {
      "tools": {
        "description": "The tools whose frontends the agent may open: the word `\"all\"`, or\na list, each entry of which adds the tools it names.",
        "$ref": "#/$defs/Tools"
      }
    },
    "additionalProperties": false,
    "required": [
      "tools"
    ],
    "examples": [
      {
        "tools": [
          "self"
        ]
      }
    ],
    "$defs": {
      "Tools": {
        "description": "Every tool, or those a list names.",
        "anyOf": [
          {
            "description": "Every tool.",
            "$ref": "#/$defs/All"
          },
          {
            "description": "The tools any entry names.",
            "type": "array",
            "items": {
              "$ref": "#/$defs/Entry"
            }
          }
        ]
      },
      "All": {
        "description": "The word `\"all\"`.",
        "oneOf": [
          {
            "description": "Every tool.",
            "type": "string",
            "const": "all"
          }
        ]
      },
      "Entry": {
        "description": "Some tools.",
        "anyOf": [
          {
            "description": "Every tool the agent that has this Frontend has, attached to it or\nof its template.",
            "$ref": "#/$defs/Itself"
          },
          {
            "description": "Every tool one agent has, attached to it or of its template.",
            "$ref": "#/$defs/OfAgent"
          },
          {
            "description": "One tool.",
            "$ref": "#/$defs/ExactTool"
          },
          {
            "description": "The tools that carry some tags.",
            "$ref": "#/$defs/Tags"
          }
        ]
      },
      "Itself": {
        "description": "The word `\"self\"`.",
        "oneOf": [
          {
            "description": "The tools of the agent that has this Frontend.",
            "type": "string",
            "const": "self"
          }
        ]
      },
      "OfAgent": {
        "description": "One agent's tools.",
        "type": "object",
        "properties": {
          "agent": {
            "description": "The agent, by its template and index.",
            "$ref": "#/$defs/ExactAgent"
          }
        },
        "additionalProperties": false,
        "required": [
          "agent"
        ]
      },
      "ExactAgent": {
        "description": "One agent, by the template it was made from and its number among\nevery agent the civilization ever made from that template. The pair is\ngiven to nothing else ever, so one that is deleted is named by\nnothing after. No other member decodes.",
        "type": "object",
        "properties": {
          "template": {
            "description": "The template the agent was made from, by id.",
            "type": "string"
          },
          "index": {
            "description": "The agent's number among all agents the civilization ever made\nfrom that template.",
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
      "ExactTool": {
        "description": "One tool, by the tool template it is made from and whose it is. One\nJSON object, `{\"template\":…,\"owner\":…}`. No other member decodes.",
        "type": "object",
        "properties": {
          "template": {
            "description": "The tool template, by id.",
            "type": "string"
          },
          "owner": {
            "description": "Whose the tool is: see [`Owner`].",
            "$ref": "#/$defs/ExactOwner"
          }
        },
        "additionalProperties": false,
        "required": [
          "template",
          "owner"
        ]
      },
      "ExactOwner": {
        "description": "Whose a tool is: the one agent it is for, or nobody in particular.\nExternally tagged on the wire, snake case:\n`{\"agent\":{\"template\":…,\"index\":…}}`, or the string `\"template\"`.",
        "oneOf": [
          {
            "description": "The one agent: a tool's whose template's image's `scope` is\n`instance`.",
            "type": "object",
            "properties": {
              "agent": {
                "$ref": "#/$defs/ExactAgent"
              }
            },
            "required": [
              "agent"
            ],
            "additionalProperties": false
          },
          {
            "description": "Nobody in particular: a tool's whose template's image's `scope`\nis `template`.",
            "type": "string",
            "const": "template"
          }
        ]
      },
      "Tags": {
        "description": "Tags: at least one, in either member or both.",
        "type": "object",
        "properties": {
          "any_tags": {
            "description": "The tool carries any one of these.",
            "type": "array",
            "items": {
              "type": "string"
            }
          },
          "all_tags": {
            "description": "The tool carries every one of these.",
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

Make a tool template, and attach it to each agent that should have it,
or list it in the `tools` of an agent template:

```json
{
  "image": {"digest": "sha256:<this image's digest>",
            "references": [{"registry": "registry.diverge.network", "name": "diverge/frontend"}]},
  "extra_memory": 0,
  "extra_disk": 0,
  "arguments": {"tools": ["self"]},
  "authorizer": "admin"
}
```

**`tools`** is the one argument, and it is required: the tools whose
frontends the agent may open. It is `"all"`, for every tool, or a list,
where each entry adds some:

| entry | the tools it adds |
|---|---|
| `"self"` | those of the agent that has this Frontend |
| `{"agent": {"template": "<agent template id>", "index": 1}}` | those of that agent |
| `{"any_tags": ["…"]}`, `{"all_tags": ["…"]}`, or both in one entry | those that carry any one, or every one, of the tags |
| `{"template": "<tool template id>", "owner": "template"}` | that shared tool |
| `{"template": "<tool template id>", "owner": {"agent": {"template": "<agent template id>", "index": 1}}}` | that tool of that agent |

- **This is what the agent is trusted with.** Whoever may open a
  tool's frontend may do whatever a person could do there.
- **An agent's tools** are those attached to it and those its agent
  template lists.
- **An agent is given by its template and index**, never by its name.
- **It is followed as it changes.** A tool detached, or that loses its
  tag, is no longer one the agent may open, and a tab open on it is
  closed.
- **Whoever may tag tools, or attach them, decides with you** what an
  entry of tags or of an agent adds. An agent allowed to do either can
  add to its own.
- **`authorizer`** must allow what the entries need: see
  [What it is allowed to do](#what-it-is-allowed-to-do).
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
  closes it, or may no longer open that frontend. While a tab is open, the tool behind it may be kept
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
  opens.** Allow it with that in mind.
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

What its template's `authorizer` allows. It makes these requests, only
for the tools `tools` names, and gives a justification with each:

| request | what for |
|---|---|
| `tools/frontend` | to open a frontend: one request for each thing a page loads or sends |
| `tools/list`, of the tools an entry names, or of every tool with `"all"` | to know which tools the agent may open, and to list them |
| `agents/list`, of one agent, and `agents/templates/get`, of its template, without its arguments | for `"self"` and an `agent` entry: to know which tools it has |

`"admin"` allows them, and everything else on your civilization. To allow
it only these, name an authorizer tool of yours that does. With `"none"`
the agent can open nothing.

- **With `"admin"`, `tools` is the only limit** on which frontends the
  agent opens. With `"all"` as well, there is none.
- **With `"all"`, it lists every tool only when the agent asks for the
  list.** While tabs are open it also keeps a `tools/list` of
  `"count": 0` open, which lists nothing and keeps it from being stopped.

## What it keeps

Nothing. Stopped, it has no tabs, and a frontend is opened again.

## If it does not work

| what the agent is told | why | what to do |
|---|---|---|
| "not one of the tools this Frontend's template lets you open" | No entry of `tools` adds it | Make the template with a `tools` that does, or attach or tag the tool |
| "this Frontend is not authorized to…" | The template's `authorizer` does not allow that request | Allow it |
| "the tab was closed" | The tool was detached, lost its tag, or was deleted | Nothing, or attach or tag it again |
| The tool's image declares no frontend | That tool has none | Nothing: it has no page to open |
| The link is no frontend's | It is a link of another kind, or one written for an older Diverge | Use the link `list_frontends` gives |
| A tab is refused for memory | The container is full | Close a tab, or make the template with more `extra_memory` |

Source: [github.com/divergenetwork/Frontend](https://github.com/divergenetwork/Frontend).
