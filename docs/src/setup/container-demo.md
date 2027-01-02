# Container Test Environment

The repository includes a container-based local environment for the Kommunikationszentrum Admin UI, SpacetimeDB module, Stalwart mail server, and Bulwark webmail. The helper builds from the current checkout and supports Docker or rootless Podman. Rust, Dioxus, and the SpacetimeDB CLI are installed in cached build layers; none are required on the host. The helper relies on the separate SolaWi demo container for OIDC and does not create an identity provider.

### Requirements

Install Git and either Docker or Podman on the host. The container engine needs network access to pull build dependencies and the SpacetimeDB, Stalwart, and Bulwark images. The SolaWi and Kommunikationszentrum containers use a shared user-defined network named `solawis-kommunikation-demo` by default.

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

Both helpers create or join the shared network. SolaWi is reachable inside it as `solawispielplatz`; Kommunikationszentrum is reachable as `kommunikationszentrum`, Stalwart as `stalwart`, and Bulwark as `bulwark`. The SolaWi helper publishes its web app at `http://127.0.0.1:8000/`. Kommunikationszentrum publishes the Admin UI at `http://127.0.0.1:8080/`, SpacetimeDB at `http://127.0.0.1:3000/`, Stalwart's admin/JMAP HTTP listener at `http://127.0.0.1:8093/`, and Bulwark at `http://127.0.0.1:8180/`. These host ports are bound to loopback; SMTP, IMAP, and other mail protocol ports are not published.

The Admin UI and module both use the OIDC issuer URL `http://127.0.0.1:8000/o`. The browser reaches SolaWi on the host loopback address. A small proxy in the Kommunikationszentrum container's network namespace forwards the same URL to the SolaWi container alias, so SpacetimeDB can retrieve OIDC discovery and signing keys without changing the token issuer. The demo profile also configures the public PKCE OAuth client `admin-app` and the callback `http://127.0.0.1:8080/callback`; the SolaWi demo seed creates that client.

Stalwart is initialized automatically with the `demo.test` domain, a local-only outbound route, and a JMAP API credential. Its data and generated credentials are stored in per-instance volumes; the API token and MTA-hook token are stored only in the private Kommunikationszentrum data volume. Stalwart permits only the Bulwark loopback origin for browser JMAP requests. The helper configures the Stalwart MTA hook to deliver topic messages to the local SpacetimeDB handler. Bulwark uses Stalwart's host URL in the browser and its container-network URL for server-side JMAP requests.

The SolaWi demo container generates an RSA OIDC signing key on first startup and stores it in its persistent volume. Restarts reuse that key, so existing OIDC identities remain valid. The private key is not copied into the image.

If you use a custom shared network, set `DEMO_NETWORK` to the same network name for both helpers. Set `DEMO_NETWORK_ALIAS` when starting SolaWi and `COMMUNICATION_NETWORK_ALIAS` when starting Kommunikationszentrum to change their DNS aliases; set `SOLAWIS_NETWORK_ALIAS` in the Kommunikationszentrum helper to match SolaWi's alias. `STALWART_NETWORK_ALIAS` can change the Stalwart DNS name. Setting `DEMO_NETWORK` to an empty string gives Kommunikationszentrum a private per-instance mail network, but disables SolaWi OIDC proxying and user synchronization.

### User synchronization

A fresh Kommunikationszentrum database contains only the module's operational defaults and the publishing identity as an admin. It creates no sample topics or subscriptions. JMAP dispatch is enabled and configured to use the local Stalwart instance. User accounts are only added by an explicit SolaWi synchronization.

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

`up` rebuilds the Admin and tooling images, pulls the configured SpacetimeDB, Stalwart, and Bulwark images, starts the services, and publishes the current checkout's module without the destructive clear-data option. It then configures Stalwart's local domain, mailboxes, API key, outbound route and MTA hook; connects SpacetimeDB to Stalwart; and synchronizes the `demo.test` domain. A schema conflict stops the publish; use `reset` only when deleting this instance's data is intended. The default SpacetimeDB image is `clockworklabs/spacetime:latest`, which can change independently of this repository; publishing is the compatibility check against the pulled server.

`down` stops the services but preserves all per-instance volumes. The volumes are selected from the checkout and current branch, or the commit ID when Git is detached. Set `DEMO_INSTANCE` to select a separate instance on the current checkout. `reset` removes the database, Stalwart, and Bulwark volumes before starting a fresh environment. `remove [instance]` stops the selected instance and deletes those volumes; it also removes a private per-instance mail network, but leaves the shared SolaWi network intact. Old branch volumes are otherwise retained. Reset the SolaWi instance separately to replace any existing `@example.test` accounts with the new `@demo.test` fixtures; startup does not migrate or rewrite existing data.

`test` runs the documented `cargo test -p spacetime-module` command in the builder image without starting services or mounting the persistent volume. Source changes are included by rebuilding with `up`; the Admin UI is served as a static release bundle rather than with live reload.

### Verify topic delivery with Bulwark

The SolaWi seed creates seven login-enabled accounts: `admin@demo.test` and `mitglied@demo.test` use `demo-only`; `mitglied2@demo.test` through `mitglied6@demo.test` use `demo-only2` through `demo-only6`. The same addresses and passwords are provisioned as Stalwart mailboxes; synchronize the SolaWi users explicitly before subscribing them in Kommunikationszentrum. Optional bulk users and accounts added later are not mirrored. These credentials are for local testing only.

To exercise the topic-to-mailbox path:

1. Start SolaWi and Kommunikationszentrum as above. If the SolaWi demo volume predates this domain change, run `./run-demo.sh reset` in the SolaWi checkout first; this deletes that instance's data and does not migrate it.
2. Create a sync token with `./run-demo.sh create-sync-token` in the Kommunikationszentrum checkout, then start SolaWi with `SPACETIME_SYNC_ENABLED=true` and `SPACETIME_WEBHOOK_TOKEN` set to that token. See the synchronization steps above. This adds the seeded SolaWi users to Kommunikationszentrum.
3. In the Kommunikationszentrum Admin UI, open Topics and create a topic using the `demo.test` domain. Topic creation provisions its Stalwart mailbox automatically. Add `mitglied@demo.test` as a subscriber using the Subscriptions view.
4. Open Bulwark at `http://127.0.0.1:8180/` and sign in as `admin@demo.test` with `demo-only`. Compose a message to the new topic address and send it.
5. Sign out of Bulwark, sign in as `mitglied@demo.test` with `demo-only`, and confirm the message is in the inbox. Stalwart routes outbound messages only to local mailboxes; its SMTP/IMAP ports are not exposed to the host.

Topics and subscriptions are intentionally not seeded. For manual instance logs, use `./run-demo.sh logs stalwart` or `./run-demo.sh logs bulwark`. The container environment is intended for local testing, not production deployment.
