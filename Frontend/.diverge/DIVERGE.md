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
  "scope": "instance",
  "frontend": true
}
---

# Frontend

The tool an agent uses other tools' frontends with.

| | |
|---|---|
| **Source** | [github.com/divergenetwork/Frontend](https://github.com/divergenetwork/Frontend) |
| **Image** | [`registry.diverge.network/diverge/frontend`](https://diverge.network/registry/diverge/frontend) |

A tool's **frontend** is its own website, made for a person: a page
to set it up, to sign in at, to watch it. An agent has no browser, so
it cannot open one. This tool is a browser for it. The agent opens a
tab on a frontend, reads the page as text or sees it as an image, and
clicks and types in it, as a person would.

It is for any frontend: an ordinary page of buttons and fields, and a
page that shows a remote desktop in a canvas, which is read by
screenshot and acted on by a point.

Each agent has a tool of its own. The image's `scope` is `instance`,
and its `mode` is `lazy`: it runs while a call is in progress, while
it has a tab open, and while a person [watches it](#watching-it).

## Adding it to your agents

It is a dependency tool. An agent's image declares it:

```json
{
  "image": { "digest": "sha256:…", "references": [{ "registry": "registry.diverge.network", "name": "diverge/frontend" }] },
  "extra_memory": 0,
  "extra_disk": 0,
  "arguments": {
    "dependency_tools": "any",
    "standalone_tools": { "tools": [] }
  }
}
```

- **`dependency_tools`** is which dependency tools' frontends the
  agent may open: a reach over the daemon's dependency tools, as a
  grant's `within` states one. `"any"`, `{"tools": […]}`, or tags. It
  is required, and a list of none, `{"tools": []}`, reaches none.
- **`standalone_tools`** is the same, for standalone tools.

**These two are what the agent is trusted with.** Whoever may open a
tool's frontend may do whatever a person could do there. Nothing
narrows them further: an agent may open every frontend they reach,
whether the tool is attached to it or not.

The tool asks its daemon for `frontend`, `get` and `list` over each,
and for nothing else.

## A frontend, and its tab

**A frontend is named by its link**, as a request from a tool carries
one, and as `list_frontends` states it:

| The tool | Its link |
|---|---|
| An agent's dependency tool | `diverge://dependency-tools/<template>/<agent template>/<agent index>/frontend` |
| A template's dependency tool | `diverge://dependency-tools/<template>/frontend` |
| A standalone tool | `diverge://standalone-tools/<template>/<index>/frontend` |

- **One tab is one frontend.** `open_frontend` opens a tab, or answers
  the one already open on that link. A tab is `t1`, `t2`, and so on,
  and is always said with the link it is connected to.
- **A tab stays on its frontend.** `navigate` sends it to another path
  beneath `/frontend`, back, forward, or loads it again. Another
  frontend is another tab.
- **A tab stays open until `close_tab` closes it.** The tool closes
  none by itself. While a tab's page keeps a connection open, the
  tool behind it stays running, so a tab that is done with is closed.
- **Nothing is kept.** The tool has no database. Stopped, it has no
  tabs, and a frontend is opened again.
- **Whether a tool has a frontend is found by opening it.** The
  daemon's list does not say. Opening one that has none is an error
  that says so.

## What a page can reach

**Its own frontend, and nothing else.** Each tab is a browser context
of its own, with a proxy of its own that serves one frontend. A page
cannot reach another tab's frontend, another tool, the internet, the
daemon, or anything else in the container. What a tab keeps, such as
cookies, is its own, and is gone when it is closed.

Every request a page makes goes to the daemon as the agent's tool,
which is who the frontend is told is asking.

**A page may copy, and may not read what was copied.** The browser
has one clipboard for all its tabs. A page writes to it, as its Copy
button does, and no page reads it of its own accord: what is there is
pasted with `press_key` and `Control+V`, which is the agent's doing.

**The tool runs nothing in a page**, and gives the agent no way to.
A click is the pointer pressed and let go, a key is a key, and what is
read is what the browser itself says of the page.

## Seeing a page

| Tool | What it answers |
|---|---|
| `take_snapshot` | The page as text: what it says, and what can be acted on. |
| `take_screenshot` | The page as an image, 1280 by 800 pixels. |
| `zoom` | A part of the page as an image, up to four times as large. |

**A snapshot** is the way to read a page and to find what to act on:

```text
tab t1 · diverge://dependency-tools/77aa…/9f2c…/0/frontend · "Set up" · /frontend/
- heading "Sign in" [level=1]
- text: Paste the key here.
- textbox "Key" [ref=e1]
- button "Done" [ref=e2]
- canvas [ref=e3] [box=0,120,1280,680]
```

- **A line is one thing**, indented beneath what holds it: its role,
  its name, and what is so of it.
- **What can be acted on has a `ref`.** An element keeps its `ref` for
  as long as it lasts, and a `ref` is good only from the last
  snapshot: one that was not in it, or whose element has gone, is
  refused, and a new snapshot says what is there.
- **A canvas and an image are stated with where they are**, as
  `[box=x,y,width,height]`. What is inside one is not text.

**A screenshot** is for what a snapshot cannot say: what is inside a
canvas, which is how a remote desktop is shown. Its pixels are what a
point's `x` and `y` are counted in, from the top left corner.

## Acting on a page

| Tool | What it does |
|---|---|
| `click` | Clicks an element, by its `ref`; twice with `double`. |
| `fill` | Sets a field, by its `ref`, to a `value`: what it held is replaced. |
| `fill_form` | Sets several fields at once. |
| `type_text` | Types where the focus is, a key at a time; Enter after with `submit`. |
| `press_key` | Presses a key or a chord, as `Enter` or `Control+V`. |
| `click_at` | Clicks a point: `left`, `right` or `middle`, 1 to 3 times as one. |
| `drag_at` | Presses at one point, moves to another, and lets go. |
| `scroll_at` | Turns the wheel at a point. |
| `navigate` | Sends the tab to another path of its frontend, `back`, `forward` or `reload`. |
| `wait_for` | Waits for the page to say a text, or to say it no longer. |
| `handle_dialog` | Answers an alert, a confirm or a prompt. |

- **Each answers the page as it is after**, as `then` says: a
  `snapshot`, a `screenshot`, or `none`. Absent, it is a snapshot for
  what acts by `ref` or by key, and a screenshot for what acts by
  point.
- **`fill` sets a field whole.** A text field takes text, a select
  the text of one of its options, a checkbox or a radio `true` or
  `false`. A select with no such option is refused, with the options
  it has.
- **A chord that is the browser's own does it.** `Control+A`,
  `Control+C`, `Control+X`, `Control+V` and `Control+Z` select all,
  copy, cut, paste and undo, as they do under a person's hands.
- **A remote desktop is used by point and by key.** `take_screenshot`
  shows it, `click_at` presses in it, and `type_text` and `press_key`
  send it keys once it has been clicked.
- **A page that opens a dialog stops there.** An alert, a confirm or
  a prompt blocks its page. Whatever is asked of the tab says so until
  `handle_dialog` answers it.

## Tabs and memory

| Tool | What it answers |
|---|---|
| `list_frontends` | The tools whose frontends the agent may open, each with its link and the tab open on it. |
| `open_frontend` | A tab on a frontend, with a first snapshot. |
| `list_tabs` | The open tabs, each with what it is connected to. |
| `close_tab` | Closes a tab. |
| `get_memory` | Each tab's memory, the browser's, and the container's. |

**A tab holds memory**: some tens of megabytes for an ordinary page,
and about a hundred for one that shows a remote desktop. The browser
itself holds about three hundred while any tab is open. The image has
1.25 GiB. `get_memory` states what each tab holds and what is free in the
container, so that an agent can tell whether another tab would fit,
or which to close. A template's `extra_memory` adds to it.

**The browser runs while there are tabs.** It starts with the first
and stops with the last, and holds no memory between.

## Watching it

The tool has a frontend of its own, for a person: it shows what the
agent does with its tabs, as it does it.

- **The tabs**, each with its page's title and path and the tool it
  is connected to, and which the agent used last.
- **One tab's page**, as the agent's browser shows it, again whenever
  it changes: the one the agent used last, or the one the watcher
  picks.
- **The pointer**, where the agent last put it, with a mark where it
  pressed and a line where it dragged.
- **What the agent does**: each call of a tool as it ends, with what
  it was done to, and why it was refused where it was.

**It is for watching, and for nothing else.** Nothing done there
reaches a page: it has no way to click, type, open or close. Which
tab is shown is all a watcher chooses, and it changes nothing for the
agent.

- **What the agent types is said by its length**, and never as
  itself. The page is shown as it is, so what a page shows of what
  was typed is seen, and what a page hides is hidden.
- **Whoever may open this tool's frontend sees what the agent sees**
  of every frontend it opens. That is who to let open it.
- **Watching starts nothing.** It opens no tab and starts no browser:
  with no tab open, it says so. While it is open, it keeps the tool
  running, as any open frontend does.
- **Nothing is recorded.** A watcher who arrives late is shown the
  last hundred things done, which are gone when the tool stops.
- **The agent does not open it.** `open_frontend` refuses the tool's
  own link.

## What it does not do

- **It does not browse the web.** A tab reaches one tool's frontend.
- **It does not read a canvas.** What is inside one is seen in a
  screenshot, by an agent that can see an image.
- **It does not download or upload a file.** A page that would save
  one does not.
- **It does not open a second window.** A tab is one page: a link or
  a script that would open another opens none, and the agent is told
  that the page tried.
- **It does not sign in for a person.** Where a frontend asks a person
  for what is only theirs to give, it is still theirs to give.
