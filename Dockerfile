# syntax=docker/dockerfile:1

FROM node:22-bookworm-slim AS frontend
WORKDIR /build
COPY package.json package-lock.json ./
RUN npm ci
COPY index.html tsconfig.json vite.config.ts ./
COPY src/ ./src/
COPY public/ ./public/
COPY scripts/ ./scripts/
RUN npm run build

# Keep this version aligned with rust-toolchain.toml. Build and runtime use
# the same Debian release so the dynamically linked Tauri libraries match.
FROM rust:1.92.0-bookworm AS backend
RUN apt-get update && apt-get install -y --no-install-recommends \
      libgtk-3-dev libwebkit2gtk-4.1-dev libayatana-appindicator3-dev \
      librsvg2-dev patchelf pkg-config \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /build
COPY rust-toolchain.toml ./
COPY src-tauri/ ./src-tauri/
COPY --from=frontend /build/dist/ ./dist/
RUN cargo build --locked --release --manifest-path src-tauri/Cargo.toml

FROM node:22-bookworm-slim AS runtime-base
ARG CODEX_VERSION=0.163.0
LABEL org.opencontainers.image.title="Lantor" \
      org.opencontainers.image.description="Lantor Web UI and Codex CLI" \
      org.opencontainers.image.licenses="Apache-2.0"

# Web-only mode opens no window, but the binary still links Tauri's libraries.
# Lantor starts agent commands through /bin/zsh. The remaining tools are useful
# in agent workspaces; project-specific toolchains can be added in a derived image.
RUN apt-get update && apt-get install -y --no-install-recommends \
      ca-certificates curl git openssh-client python3 ripgrep zsh procps \
      libgtk-3-0 libwebkit2gtk-4.1-0 libayatana-appindicator3-1 librsvg2-2 \
    && rm -rf /var/lib/apt/lists/* \
    && npm install --global "@openai/codex@${CODEX_VERSION}" \
    && npm cache clean --force \
    && install -d -o node -g node /workspace /home/node/.codex \
      "/home/node/Library/Application Support/Lantor" \
    && chmod 700 /home/node/.codex

COPY --from=backend /build/src-tauri/target/release/lantor /usr/local/bin/lantor
COPY --from=frontend /build/dist/ /opt/lantor/dist/
COPY --chown=node:node --chmod=600 docker/codex-config.toml /home/node/.codex/config.toml
COPY LICENSE /usr/share/doc/lantor/LICENSE
# Catch missing shared libraries when the image is built on the target host.
RUN ldd /usr/local/bin/lantor > /tmp/lantor-libraries \
    && cat /tmp/lantor-libraries \
    && ! grep -q 'not found' /tmp/lantor-libraries

ENV HOME=/home/node \
    CODEX_HOME=/home/node/.codex \
    LANTOR_WEB_BIND=0.0.0.0:8787 \
    LANTOR_WEB_DIST=/opt/lantor/dist \
    LANTOR_DATABASE_URL="sqlite:///home/node/Library/Application Support/Lantor/lantor.sqlite" \
    LANTOR_ATTACHMENT_DIR="/home/node/Library/Application Support/Lantor/attachments"
USER node
WORKDIR /workspace
EXPOSE 8787
# run_web_only currently listens for Ctrl-C, rather than SIGTERM.
STOPSIGNAL SIGINT
HEALTHCHECK --interval=30s --timeout=10s --start-period=30s --retries=3 \
  CMD ["curl", "--fail", "--silent", "--show-error", "--max-time", "5", "http://127.0.0.1:8787/api/health"]
CMD ["/usr/local/bin/lantor", "--web-only"]

# Opt-in client tools for controlling the host's Docker Desktop Linux engine.
# BuildKit skips these stages for the default image. No daemon runs in Lantor.
FROM docker:29.9.3-cli AS docker-cli

FROM runtime-base AS docker-host
COPY --from=docker-cli /usr/local/bin/docker /usr/local/bin/docker
COPY --from=docker-cli /usr/local/libexec/docker/cli-plugins/ /usr/local/libexec/docker/cli-plugins/
RUN docker --version && docker compose version && docker buildx version

# Keep ordinary `docker build` / Compose builds on the original runtime.
FROM runtime-base AS runtime
