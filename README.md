# Frontend

Frontend for [Diverge](https://github.com/divergenetwork/Diverge): the
tool an agent uses other tools' frontends with, through a browser of
its own.

| | |
|---|---|
| **Image** | [`registry.diverge.network/diverge/frontend`](https://diverge.network/registry/diverge/frontend) |
| **Folder** | [`Frontend`](Frontend) |
| **Document** | [`Frontend/.diverge/DIVERGE.md`](Frontend/.diverge/DIVERGE.md) |

A tool's frontend is its own website, made for a person. An agent has
no browser, so this tool is one for it: the agent opens a tab on a
frontend, reads the page as text or sees it as an image, and clicks
and types in it. The [document](Frontend/.diverge/DIVERGE.md) says how
to give an agent the tool, which frontends it may open, and what the
agent can then do.

What follows is for building and releasing the image.

## How it is made

| Part | What it is |
|---|---|
| [`link.rs`](Frontend/src/link.rs) | A frontend's link, read into the tool it names |
| [`door.rs`](Frontend/src/door.rs) | The civilization's `frontend` request, and its list of tools |
| [`proxy.rs`](Frontend/src/proxy.rs) | A tab's proxy: one frontend, and nothing else |
| [`browser.rs`](Frontend/src/browser.rs) | Chromium, headless, and the one connection that controls it |
| [`tabs.rs`](Frontend/src/tabs.rs) | The tabs, and what each is connected to |
| [`snapshot.rs`](Frontend/src/snapshot.rs) | A page as text with references, and as an image |
| [`act.rs`](Frontend/src/act.rs) | Clicks, keys, filling, navigating, waiting, dialogs |
| [`memory.rs`](Frontend/src/memory.rs) | The container's memory, and each tab's |
| [`watch.rs`](Frontend/src/watch.rs) | The tool's own frontend, where a person watches: every route a `GET` |
| [`mcp.rs`](Frontend/src/mcp.rs) | The tools |

Each tab is a browser context of its own with a proxy of its own, on
a port of the container's loopback, and the browser is started so that
everything a page asks for goes to a proxy. A tab's proxy answers for
one frontend, by the civilization's `frontend` request, and refuses the
rest. The tool runs nothing in a page.

## Building and testing

```sh
cargo test --locked
podman build -f Frontend/Containerfile .
```

The tests that need a browser run where `FRONTEND_BROWSER` names one,
a Chromium or a Chrome, and pass without one where it is not set.

`FRONTEND_BY_HAND` is for trying the image with no civilization: a JSON
object of a frontend's link to the address its tool's program serves
at, as `{"diverge://tools/<template>/frontend":
"127.0.0.1:8081"}`. With it set the civilization is not asked: a link in it
is opened at its address, and any other is not found.

## Releasing

By hand: Actions, `release frontend`, Run workflow. The image's version
is the `version` of `Frontend/Cargo.toml`.

## License

[MIT](LICENSE), © Objective Artificial Intelligence, Inc.
