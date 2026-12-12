# Frontend

Frontend for [Diverge](https://github.com/divergenetwork/Diverge): the
tool an agent uses other tools' frontends with, through a browser of
its own.

| | |
|---|---|
| **Image** | [`registry.diverge.network/diverge/frontend`](https://diverge.network/registry/diverge/frontend) |
| **Folder** | [`Frontend`](Frontend) |
| **Document** | [`Frontend/.diverge/DIVERGE.md`](Frontend/.diverge/DIVERGE.md) |

It is being built: the [document](Frontend/.diverge/DIVERGE.md) says
the rest when it is.

## Building and testing

```sh
cargo test --locked
podman build -f Frontend/Containerfile .
```

## Releasing

By hand: Actions, `release frontend`, Run workflow. The image's version
is the `version` of `Frontend/Cargo.toml`.

## License

[MIT](LICENSE), © Objective Artificial Intelligence, Inc.
