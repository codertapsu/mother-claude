# syntax=docker/dockerfile:1
# Mother Claude's HTTP API on a Linux server without a desktop
# (docs/SERVER.md): `mother-claude-server`, the sidecar's host and the
# Claude Code the Agent SDK brings. Built by scripts/server/build.sh from a
# commit's files (git archive), for linux/amd64.

# ─────────────────────────────── build ───────────────────────────────
FROM rust:1.99-trixie AS build
ENV DEBIAN_FRONTEND=noninteractive
# The desktop's GTK/WebKit headers: the library's build scripts look for
# them even when only the server is built, which does not link them.
RUN apt-get update && apt-get install -y --no-install-recommends \
      libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev librsvg2-dev \
      libxdo-dev libssl-dev pkg-config build-essential nodejs npm \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY . .
# The sidecar's scripts: the HTTP API's host is one of them.
RUN --mount=type=cache,target=/root/.npm \
    npm --prefix sidecar ci --no-audit --no-fund && npm --prefix sidecar run build
# Parallel compiles (each takes 1–2 GB under emulation).
ARG JOBS=2
# In this copy only, never the repository: the library builds as an rlib
# (its staticlib and cdylib are the desktop's), the dashboard the app embeds
# is a placeholder page (a server serves none), and the release profile
# skips LTO and uses 16 codegen units, so the build fits a laptop's Docker.
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/target \
    sed -i 's/^crate-type = \["staticlib", "cdylib", "rlib"\]$/crate-type = ["rlib"]/' \
        src-tauri/Cargo.toml \
    && grep -q '^crate-type = \["rlib"\]$' src-tauri/Cargo.toml \
    && mkdir -p dist/mother-claude/browser \
    && { [ -f dist/mother-claude/browser/index.html ] \
         || echo '<!doctype html><title>Mother Claude</title>' > dist/mother-claude/browser/index.html; } \
    && CARGO_TARGET_DIR=/target CARGO_PROFILE_RELEASE_LTO=false \
       CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 \
       cargo build --locked --release --features server --bin mother-claude-server \
         -j "$JOBS" --manifest-path src-tauri/Cargo.toml \
    && cp /target/release/mother-claude-server /usr/local/bin/

# ────────────────────────────── runtime ──────────────────────────────
FROM node:22-trixie-slim
ENV DEBIAN_FRONTEND=noninteractive
# The server links only libc, libm, libgcc_s, zlib, zstd and OpenSSL.
RUN apt-get update && apt-get install -y --no-install-recommends \
      libssl3t64 zlib1g libzstd1 ca-certificates curl git ripgrep tini procps \
    && rm -rf /var/lib/apt/lists/*
COPY --from=build /src/sidecar/package.json /src/sidecar/package-lock.json /opt/mother-claude/sidecar/
COPY --from=build /src/sidecar/dist /opt/mother-claude/sidecar/dist
# The Agent SDK and its Claude Code for glibc x64 (the musl twin is never
# used here).
RUN cd /opt/mother-claude/sidecar \
    && npm ci --omit=dev --ignore-scripts --no-audit --no-fund \
    && npm cache clean --force \
    && rm -rf node_modules/@anthropic-ai/claude-agent-sdk-linux-x64-musl \
    && ln -s /opt/mother-claude/sidecar/node_modules/@anthropic-ai/claude-agent-sdk-linux-x64/claude \
         /usr/local/bin/claude \
    && claude --version
COPY --from=build /usr/local/bin/mother-claude-server /usr/local/bin/
# Not root: Claude Code refuses to skip permissions as root.
RUN useradd -m -u 10001 -s /bin/bash mc && mkdir -p /home/mc/work && chown -R mc:mc /home/mc
USER mc
WORKDIR /home/mc
# Loopback only: a tunnel or a proxy on the host reaches it, nothing else.
# Claude Code's temporary files (its copies of the pictures it is sent) lie in
# the volume with its data: a delete finds them after an update too, and none
# stay behind in the container before.
ENV HOME=/home/mc \
    CLAUDE_CODE_TMPDIR=/home/mc/tmp \
    MOTHER_CLAUDE_HOST=127.0.0.1 \
    MOTHER_CLAUDE_SIDECAR_PATH=/opt/mother-claude/sidecar/dist/agent-bridge.js \
    MOTHER_CLAUDE_BRIDGE_HOST_PATH=/opt/mother-claude/sidecar/dist/bridge-host.js \
    MOTHER_CLAUDE_CLI=/usr/local/bin/claude \
    MOTHER_CLAUDE_LOG=info
# Its binary has the commands (status, login, …) deploy.sh runs: an image
# without this label is never asked (its binary would start a server).
LABEL dev.motherclaude.server-commands="1"
ENTRYPOINT ["/usr/bin/tini", "-g", "--"]
CMD ["/usr/local/bin/mother-claude-server"]
