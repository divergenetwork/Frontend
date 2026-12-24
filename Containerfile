# Frontend's image: a musl binary on Alpine, and the browser it shows
# other tools' frontends in.
#
# The container proxy is NOT in this image. The provider puts it beside
# the program at run time.
#
# Build from the repository's root, which is the context, and is the
# crate's own folder:
#
#     podman build -f Containerfile .
#
# The Diverge SDK comes from crates.io, so the build needs the network
# and nothing else beside the repository.
#
# Base images are pinned by digest, so the same source builds the same
# image. Change them deliberately.

# rust:1.98.0-alpine3.24: the musl toolchain is the image's default
# target, so what it builds runs on the Alpine below.
FROM docker.io/library/rust:1.98.0-alpine3.24@sha256:a10e64dd139b7387337c7fbe8aca31b959b57b2fd4c8ae20a02cf1d6ea424dce AS build

# A C toolchain, for any dependency that compiles C.
RUN apk add --no-cache build-base

WORKDIR /build

COPY Cargo.toml Cargo.lock ./
COPY src src
COPY .diverge .diverge

RUN cargo build --release --locked -p frontend

# alpine:latest, by digest.
FROM docker.io/library/alpine@sha256:28bd5fe8b56d1bd048e5babf5b10710ebe0bae67db86916198a6eec434943f8b

# The browser, which runs only while a tab is open, and with no
# display: it is never looked at but through the tool.
#
#   chromium          the browser
#   font-noto*        what pages are written in, emoji and CJK too, so
#                     that a screenshot shows what a person would see
#   tini              the container's first process: see the entrypoint
RUN apk add --no-cache chromium font-noto font-noto-emoji font-noto-cjk tini

ENV HOME=/root

COPY --from=build /build/target/release/frontend /usr/local/bin/frontend

# What the image says of itself: its type, its name, the schema of its
# arguments, what it needs, and its icons, read by the registry when the
# image is pushed. Copied from the source, the same bytes on every
# platform.
COPY .diverge /.diverge

# The program's own server, on the loopback: 8080, or whatever `PORT`
# names. Nothing is exposed: the proxy is the only thing that dials
# it, and it is beside it.

# Beneath `tini`: a browser leaves processes behind it when it ends,
# which only a container's first process can clear away.
ENTRYPOINT ["/sbin/tini", "--", "/usr/local/bin/frontend"]
