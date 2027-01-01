# Container Test Environment

The repository includes a container-based local environment for the Kommunikationszentrum Admin UI and SpacetimeDB module. The helper builds from the current checkout and supports Docker or rootless Podman. Rust, Dioxus, and the SpacetimeDB CLI are installed in cached build layers; none are required on the host. The helper relies on the separate SolaWi demo container for OIDC and does not create an identity provider.

### Requirements

Install Git and either Docker or Podman on the host. The container engine needs network access to pull build dependencies and the SpacetimeDB server image. The SolaWi and Kommunikationszentrum containers use a shared user-defined network named `solawis-kommunikation-demo` by default.

### Start the services

Start the SolaWi demo environment in one terminal:

```bash
cd /path/to/solawispielplatz
./run-demo.sh up
```

In another terminal, start Kommunikationszentrum:

```bash
cd /path/to/kommunikationszentrum
./run-demo.sh up
```

Both helpers create or join the shared network. SolaWi is reachable inside it as `solawispielplatz`; Kommunikationszentrum is reachable as `kommunikationszentrum`. The SolaWi helper publishes its web app at `http://127.0.0.1:8000/`. Kommunikationszentrum publishes the Admin UI at `http://127.0.0.1:8080/` and SpacetimeDB at `http://127.0.0.1:3000/`. These host ports are bound to loopback.

The Admin UI and module both use the OIDC issuer URL `http://127.0.0.1:8000/o`. The browser reaches SolaWi on the host loopback address. A small proxy in the Kommunikationszentrum container's network namespace forwards the same URL to the SolaWi container alias, so SpacetimeDB can retrieve OIDC discovery and signing keys without changing the token issuer. The demo profile also configures the public PKCE OAuth client `admin-app` and the callback `http://127.0.0.1:8080/callback`; the SolaWi demo seed creates that client.

The SolaWi demo container generates an RSA OIDC signing key on first startup and stores it in its persistent volume. Restarts reuse that key, so existing OIDC identities remain valid. The private key is not copied into the image.

If you use a custom shared network, set `DEMO_NETWORK` to the same network name for both helpers. Set `DEMO_NETWORK_ALIAS` when starting SolaWi and `COMMUNICATION_NETWORK_ALIAS` when starting Kommunikationszentrum to change the DNS aliases; set `SOLAWIS_NETWORK_ALIAS` in the Kommunikationszentrum helper to match SolaWi's alias. Setting `DEMO_NETWORK` to an empty string disables network attachment and therefore prevents OIDC proxying and user sync.

### User synchronization

A fresh Kommunikationszentrum database contains only the module's operational defaults and the publishing identity as an admin. It creates no sample topics, subscriptions, inbound messages, or outbound deliveries. JMAP dispatch is disabled. User accounts are only added by an explicit SolaWi synchronization.

On first startup, the helper requests a server-issued SpacetimeDB identity and stores its CLI login in the persistent data volume. The server's JWT signing keys are stored alongside the database data, so the token remains valid when the container is recreated. The helper reuses that identity on later startups so the same publisher remains an admin and can manage sync tokens. The token stays in the volume's private CLI configuration; it is not included in the image or printed by the helper.

After starting both containers, create a sync token from the Kommunikationszentrum checkout:

```bash
./run-demo.sh create-sync-token
```

The helper creates a random token with the `sync-user` permission, stores only its BLAKE3 hash in SpacetimeDB, and displays the plaintext once. Save it securely. It is not stored in the image or the container data volume. Restart the SolaWi helper with synchronization explicitly enabled and the token supplied in its environment:

```bash
read -rsp 'Kommunikationszentrum sync token: ' SPACETIME_WEBHOOK_TOKEN
printf '\n'
SPACETIME_SYNC_ENABLED=true SPACETIME_WEBHOOK_TOKEN="$SPACETIME_WEBHOOK_TOKEN" ./run-demo.sh up
```

SolaWi's default sync URL targets `http://kommunikationszentrum:3000/v1/database/kommunikation/route/user-sync`. Synchronization is disabled unless `SPACETIME_SYNC_ENABLED=true` is set. The sync token is accepted from the process environment and is not added to the image.

### Commands and persistent data

```bash
./run-demo.sh up
./run-demo.sh down
./run-demo.sh test
./run-demo.sh create-sync-token
./run-demo.sh volumes
./run-demo.sh reset
./run-demo.sh remove
```

`up` rebuilds the Admin and tooling images, pulls `clockworklabs/spacetime:latest` on each invocation, starts SpacetimeDB, and publishes the current checkout's module without the destructive clear-data option. A schema conflict stops the publish; use `reset` only when deleting this instance's data is intended. `latest` can change independently of this repository, whose SpacetimeDB Rust dependency currently specifies version `2.19.0`; publishing is the compatibility check against the pulled server.

`down` stops the services but preserves the volume. The volume is selected from the checkout and current branch, or the commit ID when Git is detached. Set `DEMO_INSTANCE` to select a separate instance on the current checkout. `reset` removes the selected volume before starting a fresh database. `remove [instance]` stops the selected instance and deletes its volume; old branch volumes are otherwise retained.

`test` runs the documented `cargo test -p spacetime-module` command in the builder image without starting services or mounting the persistent volume. Source changes are included by rebuilding with `up`; the Admin UI is served as a static release bundle rather than with live reload.

The helper does not run Stalwart, dispatch mail, or include demo application records. The container environment is intended for local testing, not production deployment.
