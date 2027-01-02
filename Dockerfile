# Build the admin bundle and keep the Rust/SpacetimeDB toolchain available for
# publishing and isolated module tests.
FROM rust:1-bookworm AS tooling
ENV DEBIAN_FRONTEND=noninteractive \
    PATH="/opt/spacetime:${PATH}"
RUN apt-get update \
    && apt-get install -y --no-install-recommends \
       b3sum \
       build-essential \
       ca-certificates \
       curl \
       libssl-dev \
       openssl \
       pkg-config \
       python3 \
    && rm -rf /var/lib/apt/lists/*
RUN rustup target add wasm32-unknown-unknown \
    && bash -o pipefail -c "curl -L --proto '=https' --tlsv1.2 -sSf https://raw.githubusercontent.com/cargo-bins/cargo-binstall/main/install-from-binstall-release.sh | bash" \
    && cargo binstall --locked --no-confirm dioxus-cli@0.8.0-alpha.4 \
    && curl -sSf https://install.spacetimedb.com \
       | SPACETIME_DOWNLOAD_ROOT=https://github.com/clockworklabs/SpacetimeDB/releases/download/v2.19.0 \
         sh -s -- --root-dir /opt/spacetime --yes

WORKDIR /workspace
COPY Cargo.toml ./Cargo.toml
COPY .cargo/ ./.cargo/
COPY admin/ ./admin/
COPY server/ ./server/
COPY nextcloud-sync/ ./nextcloud-sync/
COPY profiles/demo-container/ ./profiles/demo-container/
COPY scripts/publish_spacetime.py ./scripts/publish_spacetime.py
COPY scripts/login_local_spacetime.py ./scripts/login_local_spacetime.py
COPY scripts/create_sync_token.sh ./scripts/create_sync_token.sh
COPY scripts/create_sync_token.py ./scripts/create_sync_token.py
COPY scripts/demo_mail_setup.py ./scripts/demo_mail_setup.py
COPY scripts/configure_spacetime_egress.py ./scripts/configure_spacetime_egress.py
RUN APP_PROFILE=demo-container dx build --platform web --release --package admin \
    && APP_PROFILE=demo-container spacetime --root-dir=/opt/spacetime build --module-path server

# Runtime image only serves the built SPA and forwards OIDC requests into the
# shared network namespace of the SpacetimeDB container.
FROM python:3.12-slim AS demo-app
ENV PYTHONUNBUFFERED=1
WORKDIR /opt/kommunikation-demo
RUN useradd --uid 10001 --system --create-home app
COPY --from=tooling --chown=app:app \
    /workspace/target/dx/admin/release/web/public/ ./static/
COPY --chown=app:app scripts/serve_demo.py ./serve_demo.py
USER app
EXPOSE 8000 8080
CMD ["python", "serve_demo.py"]

# Build the isolated demo runtime from the matching upstream release and apply
# the pinned private-egress allowlist change from SpacetimeDB PR #6796.
FROM rust:1-bookworm AS spacetime-private-egress-builder
RUN apt-get update \
    && apt-get install -y --no-install-recommends \
       ca-certificates \
       curl \
       git \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /src
RUN git clone --depth 1 --branch v2.19.0 \
    https://github.com/clockworklabs/SpacetimeDB.git /src \
    && curl --fail --location --silent --show-error \
       https://github.com/clockworklabs/SpacetimeDB/commit/e9b051f30d3d0dc04c3b52bce37aaf2c7f2afb24.patch \
       --output /tmp/allow-private-egress.patch \
    && git -C /src apply \
       --include=crates/core/src/config.rs \
       --include=crates/core/src/host/host_controller.rs \
       --include=crates/core/src/host/instance_env.rs \
       /tmp/allow-private-egress.patch
RUN cargo build --locked --release -p spacetimedb-standalone

FROM clockworklabs/spacetime:v2.19.0 AS demo-spacetime
COPY --chmod=755 --from=spacetime-private-egress-builder \
    /src/target/release/spacetimedb-standalone /opt/spacetime/spacetimedb-standalone
