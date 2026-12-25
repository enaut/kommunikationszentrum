# Subscription Management

The Kommunikationszentrum web interface provides self-service subscription management for members and administrative tools for list operators.

---

## 1. Member Self-Service (Subscriptions Page)

Authenticated members manage their mailing list preferences on the **Abonnements** (Subscriptions) page:

- **Category Tabs**: Topics are organized into category tabs (e.g. *Verteilpunkt*, *Arbeitsgruppe*, and untagged *Sonstige*).
- **Inline Email Checkboxes**: Each topic card displays an inline checklist of all email addresses linked to the member's account.
  - **Multi-Email Subscriptions**: Members can subscribe one, several, or all of their linked addresses to a topic independently.
  - **Instant Toggle**: Clicking a checkbox immediately triggers `add_subscription` or `remove_subscription` via SpacetimeDB WebSockets—no "Save" button required.
- **Status & Verification Badges**:
  - `Subscribed` (Green header badge): Appears on the topic card whenever at least one email of the account is actively subscribed.
  - `Required` (Blue badge): Mandatory subscriptions (such as assigned vegetable share pickup points synced from Django) are checked and disabled to prevent accidental unsubscription.
  - `Unverified` (Orange badge): Email addresses awaiting verification cannot be subscribed until confirmed via the verification token email.

---

## 2. Admin Member Management (Members Page)

Administrators use the **Mitglieder** (Members) view to find members and open a dedicated detail page for each account. The member list continues to show the member ID, name, linked email addresses, account status, and active subscriptions.

- **Live Member Search**: Searches member ID, name, and linked email addresses. The counter shows the number of matching accounts and the total account count.
- **Member Details**: Select **Details** on a member row to open the admin-only detail page. It displays the member's SpacetimeDB identity and whether that identity is an administrator.
- **Granting Admin Privileges**: For active accounts that are not already administrators, the detail page offers **Als Admin hinzufügen**. A confirmation dialog identifies the target member and identity before invoking `register_admin_identity`. The action is disabled for inactive accounts. The existing manual identity entry and administrator removal controls remain in **Verwaltung > Einstellungen**.
- **Email Management**: The member list continues to show linked addresses. On the detail page, administrators can add an address with `admin_add_account_email` or remove an eligible address with `remove_account_email`. The primary address and externally synchronized addresses cannot be removed there.
- **Subscription Management**: The member list continues to show active subscriptions. On the detail page, administrators can add a manual subscription for an active topic and selected member email using `admin_add_subscription`, or remove an active subscription using `remove_subscription`.

---

## 3. Topic Detail & Subscriber Administration

Within each topic's detail view, administrators manage subscribers and permission tiers:

- **Subscribers Table**: Lists every active subscriber, including:
  - Member Name & Account ID
  - Subscribed Email Address
  - Subscription Status (`AutomaticallySubscribed`, `ManuallySubscribed`, `RequiredSubscribed`, etc.)
  - Permission Level (`Read` vs `Write`)
- **Permission Management**:
  - Admins can toggle permissions between `Read` (receive list broadcasts only), `Write` (authorized to post to the list via MTA), and `Moderate`.
  - Topic moderators can toggle permissions between `Read` and `Write`, but cannot grant or revoke `Moderate`.
  - Toggling invokes the `update_subscription_permission` reducer.
- **Adding Subscribers**:
  - The **+ Abonnent hinzufügen** modal provides a member search filter.
  - Topic moderators query candidates via `subscriber_search_candidates` (requiring at least 5 query characters for non-admin moderators), returning only the candidate name, account ID, and verified email address to preserve member privacy.
  - **Smart Filtering**: The member selector only shows members who have at least one verified email not yet subscribed to the topic.
  - Admins can select an explicit initial status (`SubscriptionStatus`) and permission via `admin_add_subscription`. Topic moderators are restricted to `ManuallySubscribed` or `ManuallyUnsubscribed`.
- **Removing Subscribers**:
  - Admins can deactivate any subscription, invoking `remove_subscription` (which transitions the subscription to `ManuallyUnsubscribed` and deactivates the associated one-click unsubscribe token).
  - Topic moderators can deactivate subscriptions on their assigned topics, but cannot remove peer moderators or `RequiredSubscribed` subscriptions.
