# Webhooks & Module HTTP Handlers

The Kommunikationszentrum SpacetimeDB module exposes HTTP handlers for MTA hooks, user and topic synchronisation, topic provisioning status checks, and RFC 8058 one-click unsubscriptions. Protected routes authenticate callers before performing corresponding database operations.

HTTP handlers are implemented using the `#[spacetimedb::http::handler]` macro and registered with a `#[spacetimedb::http::router]` function. All module routes are mounted under the SpacetimeDB host path `/v1/database/:name_or_identity/route/{*path}`.

---

## Request Flow

```d2
{{#include http-handler-flow.d2}}
```

---

## Route Overview

| Route | Method | Permission | Description |
|---|---|---|---|
| `/v1/database/kommunikation/route/mta-hook` | POST | `mta-hook` | Receives Stalwart MTA webhook events for each SMTP stage. |
| `/v1/database/kommunikation/route/user-sync` | POST | `sync-user` | Receives user account synchronisation requests from Django and Nextcloud. |
| `/v1/database/kommunikation/route/topic-sync` | POST | `sync-user` | Synchronises topic definitions; missing topics are provisioned only when explicitly allowed. |
| `/v1/database/kommunikation/route/topic-status` | POST | `sync-user` | Checks whether a topic is provisioned on Stalwart. |
| `/v1/database/kommunikation/route/mailing-list/unsubscribe` | POST | _(query token)_ | RFC 8058 One-Click List-Unsubscribe handler. |

---

## Security Model

The host delegates `Authorization` handling entirely to module handlers. As a result, `HandlerContext` does not expose a `sender()` identity — handlers must verify authentication themselves before executing any logic.

| Concept | Detail |
|---|---|
| Token storage | Only a BLAKE3 cryptographic hash of the plaintext token is stored in the `webhook_tokens` table. |
| Token permissions | Each token carries a `permissions: Vec<String>` column; the handler checks the required permission for the route before proceeding. |
| Token management | Create and revoke tokens via admin-only reducers (`create_webhook_token`, `revoke_webhook_token`) or the Admin Web UI. See [Managing Webhook Tokens / Token Generation](../module-publishing.md#managing-webhook-tokens). |
| One-click unsubscribe | Uses unique per-subscription tokens in the query string (`?token=...`), validated against the `subscription_unsubscribe_tokens` table. |

---

## Implementation Notes

- HTTP handler source lives in `server/src/http_handlers.rs`.
- MTA stage-processing helpers are implemented in `server/src/services/mta/`. Handlers invoke the helpers inside `ctx.with_tx(...)`.
- Database writes inside handlers must use `ctx.with_tx(|tx| { ... })` to ensure atomicity. Handlers must not hold transactions across blocking I/O.
