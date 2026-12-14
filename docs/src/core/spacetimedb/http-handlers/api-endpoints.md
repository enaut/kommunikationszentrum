# API Endpoints Reference

All module HTTP routes are mounted under the SpacetimeDB host path:

```
/v1/database/:name_or_identity/route/{*path}
```

---

## Endpoints

| Method | Path | Permission | Content-Type | Description |
|---|---|---|---|---|
| POST | `/v1/database/kommunikation/route/mta-hook` | `mta-hook` | `application/json` | Receives Stalwart MTA hook events. Request: `stalwart_mta_hook_types::Request`. Response: `stalwart_mta_hook_types::Response`. |
| POST | `/v1/database/kommunikation/route/user-sync` | `sync-user` | `application/json` | Receives user account sync requests from Django. See [User Synchronisation](./user-sync.md) for the full payload shape. |
| POST | `/v1/database/kommunikation/route/topic-sync` | `sync-user` | `application/json` | Synchronises topic definitions. Missing topics are provisioned only when `create_if_missing` is `true`. |
| POST | `/v1/database/kommunikation/route/topic-status` | `sync-user` | `application/json` | Reports whether a topic is provisioned on Stalwart. |
| POST | `/v1/database/kommunikation/route/mailing-list/unsubscribe?token={token}` | _(token in query)_ | `text/plain` | RFC 8058 One-Click List-Unsubscribe handler. Payload must be `List-Unsubscribe=One-Click`. |

---

## Authentication

Protected endpoints (`mta-hook`, `user-sync`, `topic-sync`, `topic-status`) require a bearer token in the `Authorization` header:

```
Authorization: Bearer <token>
```

Tokens are created via the admin-only `create_webhook_token` reducer and stored as a BLAKE3 hash in the `webhook_tokens` table (see [Managing Webhook Tokens / Token Generation](../module-publishing.md#managing-webhook-tokens) for step-by-step instructions on generating and registering tokens). Each token carries a `permissions` list; the handler rejects requests whose token lacks the required permission for the route.

The one-click unsubscribe endpoint authenticates the subscriber via the `token` query parameter, validated against `subscription_unsubscribe_tokens`.

---

## Request Examples

**MTA Hook (DATA stage):**

```bash
curl -X POST "http://localhost:3000/v1/database/kommunikation/route/mta-hook" \
  -H "Content-Type: application/json" \
  -H "Authorization: Bearer <token>" \
  -d '{"context":{"stage":"data","client":{"ip":"192.168.1.100","port":54321},"server":{"ip":"127.0.0.1","port":25}},"envelope":{"from":{"address":"alice@example.org"},"to":[{"address":"team@solawi.example.org"}]},"message":{"headers":[["From","alice@example.org"],["Subject","Update"]],"contents":"Hello team!","size":11}}'
```

**User sync:**

This request does not provision missing topics because `create_missing_topics` is false. Use the complete payload shape documented in [User Synchronisation](./user-sync.md).

```bash
curl -X POST "http://localhost:3000/v1/database/kommunikation/route/user-sync" \
  -H "Content-Type: application/json" \
  -H "Authorization: Bearer <token>" \
  -d '{"action":"upsert","create_missing_topics":false,"user":{"external_id":"12345","name":"Test User","is_active":true,"emails":[{"email":"test@example.org","is_primary":true,"is_verified":true}],"topics":[{"name":"Gartenbau","email_address":"ag-garten@solawi.example.org","description":"AG Garten","required":true,"default_permission":"write"}]}}'
```

**Topic sync:**

`create_if_missing` defaults to `false`. If a topic is not provisioned, the handler returns `200 OK` with `"status":"skipped"`; set the flag to `true` only when the caller is authorized to provision that list.

```bash
curl -X POST "http://localhost:3000/v1/database/kommunikation/route/topic-sync" \
  -H "Content-Type: application/json" \
  -H "Authorization: Bearer <token>" \
  -d '{"action":"upsert","create_if_missing":false,"topic":{"name":"Gartenbau","email_address":"ag-garten@solawi.example.org","description":"AG Garten","visibility":"public","default_permission":"read","categories":["Arbeitsgruppe"]}}'
```

**Topic status:**

The `provisioned` response is true only when the topic has a Stalwart app password assigned; a topic record alone is not sufficient.

```bash
curl -X POST "http://localhost:3000/v1/database/kommunikation/route/topic-status" \
  -H "Content-Type: application/json" \
  -H "Authorization: Bearer <token>" \
  -d '{"email_address":"ag-garten@solawi.example.org"}'
```

Example response:

```json
{"email_address":"ag-garten@solawi.example.org","provisioned":false}
```

**One-Click Unsubscribe (RFC 8058):**

```bash
curl -X POST "http://localhost:3000/v1/database/kommunikation/route/mailing-list/unsubscribe?token=sub-1-xyz..." \
  -H "Content-Type: text/plain" \
  -d "List-Unsubscribe=One-Click"
```

