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
    && curl -sSf https://install.spacetimedb.com | sh -s -- --root-dir /opt/spacetime --yes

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
COPY scripts/demo_mail_setup.py ./scripts/demo_mail_setup.py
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
