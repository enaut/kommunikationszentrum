# Django Integration

This chapter configures `solawispielplatz` to synchronize Django users and Verteilpunkt memberships with the Kommunikationszentrum SpacetimeDB module.

### Prerequisites

- Publish the Kommunikationszentrum module with the `user-sync`, `topic-sync`, and `topic-status` HTTP routes.
- Create a webhook token with the `sync-user` permission. See [Managing Webhook Tokens](../core/spacetimedb/module-publishing.md#managing-webhook-tokens).
- Configure the Django settings below in `settings_local.py`. Do not commit the plaintext webhook token.

### Django settings

```python
SPACETIME_WEBHOOK_TOKEN = "<plaintext-token>"
SPACETIME_SYNC_ENABLED = True
SPACETIME_SYNC_URL = "http://localhost:3000/v1/database/kommunikation/route/user-sync"
SPACETIME_TOPIC_SYNC_URL = "http://localhost:3000/v1/database/kommunikation/route/topic-sync"
SPACETIME_TOPIC_STATUS_URL = "http://localhost:3000/v1/database/kommunikation/route/topic-status"
SPACETIME_SYNC_TIMEOUT = 5

# Signal-driven Verteilpunkt synchronization:
SPACETIME_SYNC_VERTEILPUNKT_SUBSCRIPTIONS = True
SPACETIME_AUTO_CREATE_VERTEILPUNKT_TOPICS = False
```

`SPACETIME_TOPIC_SYNC_URL` and `SPACETIME_TOPIC_STATUS_URL` default to replacing `/user-sync` in `SPACETIME_SYNC_URL` with `/topic-sync` and `/topic-status`, respectively. Set them explicitly when the routes use different URLs.

| Setting | Default | Effect |
|---|---:|---|
| `SPACETIME_SYNC_ENABLED` | `True` | Enables Django webhooks and the management command. |
| `SPACETIME_SYNC_VERTEILPUNKT_SUBSCRIPTIONS` | `True` | Signal-driven user sync includes current-year VP memberships and responsible-person assignments. When `False`, it adds no VP subscriptions; explicit unsubscriptions still run. |
| `SPACETIME_AUTO_CREATE_VERTEILPUNKT_TOPICS` | `False` | Signal-driven sync may provision missing VP topics only when `True`. With the migration default `False`, signals update existing provisioned topics and user sync skips memberships for unprovisioned topics. |

The two Verteilpunkt settings apply to Django signals. The management command's explicit VP selectors and per-list confirmation are separate. A selected missing list is created only after the command receives an affirmative answer, regardless of `SPACETIME_AUTO_CREATE_VERTEILPUNKT_TOPICS`.

### Management command

Run from the `solawispielplatz` checkout. The command always selects active users and uses assignments in the current `SolawiJahr` for VP membership filtering.

```bash
# Sync all active users' core account data, without VP membership updates.
python src/manage.py sync_users_to_spacetimedb

# Inspect the data-only sync plan without changing users or lists.
python src/manage.py sync_users_to_spacetimedb --dry-run

# Sync active members of one or more selected Verteilpunkte.
python src/manage.py sync_users_to_spacetimedb \
  --verteilpunkt "VP Nord" \
  --verteilpunkt vp-sued@example.org

# Sync active members of every VP with a current-year Ernteanteil assignment.
python src/manage.py sync_users_to_spacetimedb --all-verteilpunkte
```

`--verteilpunkt` accepts a unique VP name or mailing-list address and may be repeated. Unknown or ambiguous selectors fail before the command syncs users. A selected VP may have no active members; its list can still be created if the operator confirms.

With VP selectors, the command syncs active users assigned to the selected VP set and the responsible people for those VPs. Membership selection uses the current year; a responsible person is included even without a current-year assignment. `--all-verteilpunkte` still selects only VPs with current-year assignments, then includes their responsible people. Without either selector, the command syncs all active users but does not add or remove VP memberships. `--limit N` limits the number of users processed.

For each synchronized VP topic, the account's primary email gets `RequiredSubscribed`; each synchronized alternative email gets `AutomaticallySubscribed`. This also applies when the account is included because its user is the VP's responsible person rather than a current-year member. Responsible people receive `Moderate` permission on each of their account email subscriptions. This per-subscription grant does not change the topic-wide default permission and is add-only: if responsibility ends but the person remains a member, the moderation permission is retained. When they are neither a member nor responsible for the VP, sync deactivates their sync-managed subscriptions; manually subscribed addresses are preserved and may retain effective moderation access. Use `--all-verteilpunkte` to apply the selected current-year VP assignments and responsible-person access to existing active users.

Before syncing users, the command checks each selected list through `/topic-status`. A list is considered present only when provisioned on the target Stalwart server. For every missing list, the command asks `Create Verteilpunkt mailing list ...? [y/N]`. It collects all answers before creating any lists. An affirmative answer provisions that list; a negative answer skips that VP's membership updates while still syncing the selected members' core user data. If a missing list requires approval and the command has no interactive terminal, it exits before syncing users or creating lists. Use `--dry-run` to inspect the plan first.

### User synchronization flow

```d2
{{#include event-flow-user-sync.d2}}
```

Django user, assignment, and Verteilpunkt-responsibility signals send account updates to `/user-sync`; Verteilpunkt signals also synchronize topic definitions through `/topic-sync`. Changing or clearing `Verteilpunkt.verantwortlich` syncs both the former and new responsible person. With the default `SPACETIME_AUTO_CREATE_VERTEILPUNKT_TOPICS = False`, user sync accepts VP subscriptions only for topics already provisioned on the target server. Setting it to `True` allows signal payloads to request provisioning of missing topics.

See [User Synchronisation](../core/spacetimedb/http-handlers/user-sync.md) for request fields and endpoint behavior, and [API Endpoints](../core/spacetimedb/http-handlers/api-endpoints.md) for the topic-status and topic-sync routes.

### Identity derivation

The account's SpacetimeDB `Identity` is computed deterministically from the OIDC issuer URL and the user's `external_id` (OIDC `sub` claim):

```rust
let identity = Identity::from_claims(OIDC_ISSUER_URL, &data.external_id);
```

The identity stored in `account` therefore matches the identity presented by the user's browser through the Admin UI OAuth flow; no additional mapping is needed.
