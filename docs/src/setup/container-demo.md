# Container Test Environment

The repository includes a container-based local environment for the Kommunikationszentrum Admin UI, SpacetimeDB module, Stalwart mail server, and Bulwark webmail. The helper builds from the current checkout and supports Docker or rootless Podman. Rust, Dioxus, and the SpacetimeDB CLI are installed in cached build layers; none are required on the host. The helper relies on the separate SolaWi demo container for OIDC and does not create an identity provider.

### Requirements

Install Git and either Docker or Podman on the host. The container engine needs network access to pull build dependencies and the SpacetimeDB, Stalwart, and Bulwark images. The SolaWi and Kommunikationszentrum containers use a shared user-defined network named `solawis-kommunikation-demo` by default.

### Start the services

Start the full suite from the Kommunikationszentrum checkout, passing the SolaWi checkout path explicitly:

```bash
cd /path/to/kommunikationszentrum
./run-demo.sh up --solawis-dir /path/to/solawispielplatz
```

The coordinator starts both stacks in detached containers, enables user synchronization, runs the active-user `sync-users` catch-up, and returns after both applications are ready. It prints the SolaWi checkout and URL while starting it. The SolaWi checkout does not need to be next to the Kommunikationszentrum checkout. Both helpers join the shared network. SolaWi is reachable inside it as `solawispielplatz`; Kommunikationszentrum is reachable as `kommunikationszentrum`, Stalwart as `stalwart`, and Bulwark as `bulwark`. SolaWi publishes its web app at `http://127.0.0.1:8000/`. Kommunikationszentrum publishes the Admin UI at `http://127.0.0.1:8080/`, SpacetimeDB at `http://127.0.0.1:3000/`, Stalwart's admin/JMAP HTTP listener at `http://127.0.0.1:8093/`, and Bulwark at `http://127.0.0.1:8180/`. These host ports are bound to loopback; SMTP, IMAP, and other mail protocol ports are not published.

The Admin UI and module both use the OIDC issuer URL `http://127.0.0.1:8000/o`. The browser reaches SolaWi on the host loopback address. A small proxy in the Kommunikationszentrum container's network namespace forwards the same URL to the SolaWi container alias, so SpacetimeDB can retrieve OIDC discovery and signing keys without changing the token issuer. The demo profile also configures the public PKCE OAuth client `admin-app` and the callback `http://127.0.0.1:8080/callback`; the SolaWi demo seed creates that client.

Stalwart is initialized automatically with the `demo.test` domain, a local-only outbound route, and a JMAP API credential. Its data and generated credentials are stored in per-instance volumes; the API token and MTA-hook token are stored only in the private Kommunikationszentrum data volume. Stalwart permits only the Bulwark loopback origin for browser JMAP requests. The helper configures the Stalwart MTA hook to deliver topic messages to the local SpacetimeDB handler. Bulwark uses Stalwart's host URL in the browser and its container-network URL for server-side JMAP requests.

The SolaWi demo container generates an RSA OIDC signing key on first startup and stores it in its persistent volume. Restarts reuse that key, so existing OIDC identities remain valid. The private key is not copied into the image.

If you use a custom shared network, set `DEMO_NETWORK` to the same network name for both helpers. Set `DEMO_NETWORK_ALIAS` when starting SolaWi and `COMMUNICATION_NETWORK_ALIAS` when starting Kommunikationszentrum to change their DNS aliases; set `SOLAWIS_NETWORK_ALIAS` in the Kommunikationszentrum helper to match SolaWi's alias. `STALWART_NETWORK_ALIAS` can change the Stalwart DNS name. Setting `DEMO_NETWORK` to an empty string gives Kommunikationszentrum a private per-instance mail network, but disables SolaWi OIDC proxying and user synchronization.

### User synchronization

A fresh Kommunikationszentrum database contains only the module's operational defaults and the publishing identity as an admin. It creates no sample topics or subscriptions. JMAP dispatch is enabled and configured to use the local Stalwart instance. The coordinated startup enables change-triggered SolaWi synchronization and runs `sync-users` once after SolaWi is ready, so existing active accounts are copied too. Coordinated reset also performs this initial active-user sync after reseeding.

On first startup, the helper requests a server-issued SpacetimeDB identity and stores its CLI login in the persistent data volume. The server's JWT signing keys are stored alongside the database data, so the token remains valid when the container is recreated. The helper reuses that identity on later startups so the same publisher remains an admin and can manage sync tokens. The token stays in the volume's private CLI configuration; it is not included in the image or printed by the helper.

The coordinator creates a random webhook token with only the `sync-user` permission, stores its BLAKE3 hash in SpacetimeDB, and passes the plaintext directly to the SolaWi container environment. A private copy is kept on the host under `$XDG_STATE_HOME/kommunikation-demo/` (or `$HOME/.local/state/kommunikation-demo/` when `XDG_STATE_HOME` is unset), with directory mode `0700` and file mode `0600`. It is not displayed during coordinated startup or included in either image. `down` keeps this token for restarts. A coordinated `reset --solawis-dir PATH` clears both applications' data and creates a replacement token. A coordinated `remove --solawis-dir PATH` deletes both stacks' data and the local token file.

For standalone operation, `./run-demo.sh create-sync-token` creates or reuses the same local token and displays it so it can be supplied manually. SolaWi synchronization remains disabled by default when its helper is run independently; the coordinator enables it for the integrated suite. Its default sync URL is `http://kommunikationszentrum:3000/v1/database/kommunikation/route/user-sync`.

### Commands and persistent data

From the Kommunikationszentrum checkout, the coordinated commands are:

```bash
./run-demo.sh up --solawis-dir /path/to/solawispielplatz
./run-demo.sh down --solawis-dir /path/to/solawispielplatz
./run-demo.sh reset --solawis-dir /path/to/solawispielplatz
./run-demo.sh remove --solawis-dir /path/to/solawispielplatz
```

Without `--solawis-dir`, `up` and `down` operate on Kommunikationszentrum alone. If a local SolaWi sync token exists, `reset` and `remove` require `--solawis-dir` so the companion stack is stopped and its token is rotated or removed consistently. The helper also accepts `SOLAWIS_DIR` as an environment variable in place of the option.

`up` rebuilds the Admin, tooling, and demo-only SpacetimeDB images, pulls the configured Stalwart and Bulwark images, starts the services, and publishes the current checkout's module without the destructive clear-data option. It then configures Stalwart's local domain, mailboxes, API key, outbound route and MTA hook; connects SpacetimeDB to Stalwart; and synchronizes the `demo.test` domain. When `--solawis-dir` is supplied, it creates or reuses the local sync token, starts SolaWi detached with synchronization enabled, and waits for both stacks to be ready. A schema conflict stops the publish; use coordinated `reset` only when deleting both instances' data is intended. The demo-only SpacetimeDB runtime is built from `v2.19.0` with the pinned private-egress change from upstream PR #6796; it is not intended for shared or production servers.

`down` stops the selected services but preserves their data volumes and the local sync token. The volumes are selected from each checkout and current branch, or the commit ID when Git is detached. Set `DEMO_INSTANCE` to select a separate instance on the current checkout; coordinated commands pass the same instance name to both helpers. `reset` removes the database, Stalwart, Bulwark, and (when coordinated) SolaWi data before starting fresh; it also replaces the sync token. `remove [instance]` stops the selected services and deletes their volumes; coordinated removal also deletes the local sync-token file. Private per-instance mail networks are removed, while the shared SolaWi network is retained. Old branch volumes are otherwise retained. Startup does not migrate or rewrite existing data.

SolaWi can still be started on its own with `./run-demo.sh up`; `./run-demo.sh up --detach` leaves its container running in the background, and `./run-demo.sh down` stops it without deleting its data.

`test` runs the documented `cargo test -p spacetime-module` command in the builder image without starting services or mounting the persistent volume. Source changes are included by rebuilding with `up`; the Admin UI is served as a static release bundle rather than with live reload.

### Verify topic delivery with Bulwark

The SolaWi seed creates seven login-enabled accounts: `admin@demo.test` and `mitglied@demo.test` use `demo-only`; `mitglied2@demo.test` through `mitglied6@demo.test` use `demo-only2` through `demo-only6`. The same addresses and passwords are provisioned as Stalwart mailboxes. The coordinated startup syncs seeded users automatically; subsequent user, bulk-seed, and account changes use the enabled integration. These credentials are for local testing only.

To exercise the topic-to-mailbox path:

1. Start both stacks with the coordinated command above. If the SolaWi demo volume predates this domain change, coordinated `reset` deletes both instances' data and starts both fresh.
2. The coordinator enables user synchronization and supplies the token, so the seeded SolaWi users are added to Kommunikationszentrum during startup.
3. In the Kommunikationszentrum Admin UI, open Topics and create a topic using the `demo.test` domain. Topic creation provisions its Stalwart mailbox automatically. Add `mitglied@demo.test` as a subscriber using the Subscriptions view.
4. Open Bulwark at `http://127.0.0.1:8180/` and sign in as `admin@demo.test` with `demo-only`. Compose a message to the new topic address and send it.
5. Sign out of Bulwark, sign in as `mitglied@demo.test` with `demo-only`, and confirm the message is in the inbox. Stalwart routes outbound messages only to local mailboxes; its SMTP/IMAP ports are not exposed to the host.

Topics and subscriptions are intentionally not seeded. For manual instance logs, use `./run-demo.sh logs stalwart` or `./run-demo.sh logs bulwark`. The container environment is intended for local testing, not production deployment.
