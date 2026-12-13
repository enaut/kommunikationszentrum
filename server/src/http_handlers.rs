use crate::models::account::webhook_tokens;
use crate::models::mta::blocked_ips;
use crate::models::topic::{
    MessageTopic, SubscriptionPermission, TopicSyncData, TopicVisibility, message_topics,
};
use crate::reducers::{
    UserSyncData, do_reconcile_users, do_sync_user, unsubscribe_subscription_by_token,
};
use crate::services::stalwart::topic::provision_stalwart_topic_mailbox;
use log::info;
use serde::Deserialize;
use serde_json::json;
use spacetimedb::http::{
    Body, HandlerContext, Request as HttpRequest, Response as HttpResponse, Router,
};
use stalwart_mta_hook_types::{Request as MtaHookRequest, Response as MtaHookResponse, Stage};
use std::collections::HashSet;

fn json_response(status: u16, value: serde_json::Value) -> HttpResponse {
    let body = serde_json::to_vec(&value).unwrap_or_default();
    HttpResponse::builder()
        .status(status)
        .header("content-type", "application/json")
        .body(Body::from_bytes(body))
        .unwrap()
}

fn token_has_permission(ctx: &mut HandlerContext, token: &str, permission: &str) -> bool {
    info!("Check if token has permission");
    let hash = hex::encode(blake3::hash(token.as_bytes()).as_bytes());
    ctx.with_tx(|tx| {
        if let Some(t) = tx.db.webhook_tokens().token_hash().find(&hash) {
            let permission = t.active && t.permissions.iter().any(|p| p == permission);
            info!("Token has permission: {}", permission);
            permission
        } else {
            info!("Token not found");
            false
        }
    })
}

pub fn evaluate_connect_stage(is_blocked: bool) -> MtaHookResponse {
    if is_blocked {
        MtaHookResponse::reject(550, "IP blocked".to_string())
    } else {
        MtaHookResponse::accept()
    }
}

#[spacetimedb::http::handler]
fn mta_hook_handler(ctx: &mut HandlerContext, request: HttpRequest) -> HttpResponse {
    let token = match request
        .headers()
        .get("authorization")
        .and_then(|hv| hv.to_str().ok())
        .and_then(|s| {
            s.strip_prefix("Bearer ")
                .or_else(|| s.strip_prefix("bearer "))
        })
        .map(|s| s.trim().to_string())
    {
        Some(t) => t,
        None => return json_response(401, json!({"error":"missing Authorization bearer token"})),
    };
    if !token_has_permission(ctx, &token, "mta-hook") {
        return json_response(403, json!({"error":"forbidden"}));
    }

    let body_bytes: Vec<u8> = request.into_body().into_bytes().into();
    let mta_req: MtaHookRequest = match serde_json::from_slice(&body_bytes) {
        Ok(req) => req,
        Err(_) => {
            info!("Failed to parse MtaHookRequest");
            return json_response(400, json!({"error":"invalid JSON"}));
        }
    };

    let resp = match mta_req.context.stage {
        Stage::Data => {
            ctx.with_tx(|tx| crate::services::mta::handle_data_stage(tx, &mta_req, tx.timestamp))
        }
        Stage::Connect => {
            let blocked = ctx.with_tx(|tx| {
                let client_ip = &mta_req.context.client.ip;
                tx.db
                    .blocked_ips()
                    .ip()
                    .find(client_ip)
                    .map_or(false, |b| b.active)
            });

            evaluate_connect_stage(blocked)
        }
        Stage::Ehlo | Stage::Mail | Stage::Rcpt | Stage::Auth => MtaHookResponse::accept(),
    };

    let body = serde_json::to_vec(&resp).unwrap_or_default();
    HttpResponse::builder()
        .status(200)
        .header("content-type", "application/json")
        .body(Body::from_bytes(body))
        .unwrap()
}

#[derive(Deserialize)]
struct UserSyncPayload {
    action: String,
    user: UserSyncData,
    #[serde(default)]
    create_missing_topics: bool,
}

#[derive(Deserialize)]
struct UnsubscribeRequest {
    token: String,
}

fn query_param_token_from_query(query: Option<&str>) -> Option<String> {
    let query = query?;
    for pair in query.split('&') {
        let mut parts = pair.splitn(2, '=');
        let key = parts.next()?.trim();
        let value = parts.next().unwrap_or_default().trim();
        if (key == "token" || key == "unsubscribe_token") && !value.is_empty() {
            return Some(value.to_string());
        }
    }
    None
}

fn parse_unsubscribe_token(
    method: &str,
    query: Option<&str>,
    body_bytes: &[u8],
) -> Result<String, (u16, &'static str)> {
    if method != "POST" {
        return Err((405, "method not allowed"));
    }

    if let Some(raw_token) = query_param_token_from_query(query) {
        let token = urlencoding::decode(&raw_token)
            .map(|s| s.into_owned())
            .unwrap_or(raw_token);
        let body_str = String::from_utf8_lossy(body_bytes).trim().to_string();
        if body_str == "List-Unsubscribe=One-Click" {
            return Ok(token);
        }
        if let Ok(payload) = serde_json::from_slice::<UnsubscribeRequest>(body_bytes) {
            if !payload.token.trim().is_empty() {
                return Ok(payload.token);
            }
            return Ok(token);
        }
        return Err((400, "invalid one-click payload"));
    }

    if let Ok(payload) = serde_json::from_slice::<UnsubscribeRequest>(body_bytes) {
        if !payload.token.trim().is_empty() {
            return Ok(payload.token);
        }
    }

    Err((400, "missing token query parameter"))
}

#[spacetimedb::http::handler]
fn mailing_list_unsubscribe_handler(
    ctx: &mut HandlerContext,
    request: HttpRequest,
) -> HttpResponse {
    let method = request.method().as_str().to_string();
    let query = request.uri().query().map(|q| q.to_string());

    if method == "GET" {
        if let Some(raw_token) = query_param_token_from_query(query.as_deref()) {
            let token = urlencoding::decode(&raw_token)
                .map(|s| s.into_owned())
                .unwrap_or(raw_token);
            let base_url = crate::config::FRONTEND_BASE_URL;
            let redirect_url = format!(
                "{}/?unsubscribe_token={}",
                base_url.trim_end_matches('/'),
                token
            );
            return HttpResponse::builder()
                .status(303)
                .header("location", redirect_url)
                .body(Body::from_bytes(Vec::new()))
                .unwrap();
        }
    }

    let body_bytes: Vec<u8> = request.into_body().into_bytes().into();

    let token = match parse_unsubscribe_token(&method, query.as_deref(), &body_bytes) {
        Ok(token) => token,
        Err((405, _)) => {
            return HttpResponse::builder()
                .status(405)
                .header("allow", "POST")
                .body(Body::from_bytes(b"method not allowed".to_vec()))
                .unwrap();
        }
        Err((status, msg)) => {
            return json_response(status, json!({ "error": msg }));
        }
    };

    let result = ctx.with_tx(|tx| unsubscribe_subscription_by_token(tx, token.clone()));

    match result {
        Ok(()) => json_response(200, json!({"status": "unsubscribed"})),
        Err(e) => {
            if e.contains("token") || e.contains("Subscription") {
                json_response(404, json!({"error": e}))
            } else {
                json_response(500, json!({"error": e}))
            }
        }
    }
}

fn retain_provisioned_topics(
    topics: &mut Vec<TopicSyncData>,
    provisioned_emails: &HashSet<String>,
) -> Vec<String> {
    let skipped = topics
        .iter()
        .filter(|topic| !provisioned_emails.contains(&topic.email_address))
        .map(|topic| topic.email_address.clone())
        .collect();
    topics.retain(|topic| provisioned_emails.contains(&topic.email_address));
    skipped
}

#[spacetimedb::http::handler]
fn user_sync_handler(ctx: &mut HandlerContext, request: HttpRequest) -> HttpResponse {
    let token = match request
        .headers()
        .get("authorization")
        .and_then(|hv| hv.to_str().ok())
        .and_then(|s| {
            s.strip_prefix("Bearer ")
                .or_else(|| s.strip_prefix("bearer "))
        })
        .map(|s| s.trim().to_string())
    {
        Some(t) => t,
        None => return json_response(401, json!({"error":"missing Authorization bearer token"})),
    };
    if !token_has_permission(ctx, &token, "sync-user") {
        return json_response(403, json!({"error":"forbidden"}));
    }

    let body_bytes: Vec<u8> = request.into_body().into_bytes().into();
    let mut payload: UserSyncPayload = match serde_json::from_slice(&body_bytes) {
        Ok(p) => p,
        Err(_) => return json_response(400, json!({"error":"invalid JSON"})),
    };

    if payload.action == "upsert" && payload.create_missing_topics {
        for topic in &payload.user.topics {
            let needs_provisioning = ctx.with_tx(|tx| {
                match tx
                    .db
                    .message_topics()
                    .email_address()
                    .find(&topic.email_address)
                {
                    None => true,
                    Some(existing) => existing.app_password_id.is_none(),
                }
            });

            if needs_provisioning {
                info!(
                    "Provisioning Stalwart mailbox for topic '{}' ({})",
                    topic.name, topic.email_address
                );
                let visibility = match TopicVisibility::parse(&topic.visibility) {
                    Ok(v) => v,
                    Err(e) => {
                        return json_response(
                            400,
                            json!({"error": format!("Invalid topic visibility: {}", e)}),
                        );
                    }
                };
                let default_perm = match &topic.default_permission {
                    Some(p) => match SubscriptionPermission::parse(p) {
                        Ok(perm) => perm,
                        Err(e) => {
                            return json_response(
                                400,
                                json!({"error": format!("Invalid topic default_permission: {}", e)}),
                            );
                        }
                    },
                    None => SubscriptionPermission::Read,
                };
                if let Err(err) = provision_stalwart_topic_mailbox(
                    ctx,
                    &topic.name,
                    &topic.email_address,
                    &topic.description,
                    visibility,
                    default_perm,
                ) {
                    log::error!(
                        "Failed to provision Stalwart mailbox for topic '{}': {}",
                        topic.email_address,
                        err
                    );
                    return json_response(
                        500,
                        json!({
                            "error": format!(
                                "Failed to provision topic '{}': {}",
                                topic.email_address, err
                            )
                        }),
                    );
                }
            }
        }
    } else if payload.action == "upsert" {
        // User sync is never allowed to create a topic implicitly. Only retain
        // assignments whose topic is already provisioned on the target server.
        let provisioned_emails: HashSet<String> = ctx.with_tx(|tx| {
            payload
                .user
                .topics
                .iter()
                .filter_map(|topic| {
                    tx.db
                        .message_topics()
                        .email_address()
                        .find(&topic.email_address)
                        .filter(|existing| existing.app_password_id.is_some())
                        .map(|_| topic.email_address.clone())
                })
                .collect()
        });
        for email_address in
            retain_provisioned_topics(&mut payload.user.topics, &provisioned_emails)
        {
            info!(
                "Skipping subscription sync for unprovisioned topic '{}'",
                email_address
            );
        }
    }

    let user_data_str = match serde_json::to_string(&payload.user) {
        Ok(s) => s,
        Err(_) => return json_response(500, json!({"error":"serialization failed"})),
    };

    let result: Result<(), String> =
        ctx.with_tx(|tx| do_sync_user(tx, payload.action.clone(), user_data_str.clone()));

    match result {
        Ok(()) => json_response(
            200,
            json!({"status":"success","action":payload.action,"external_id":payload.user.external_id}),
        ),
        Err(e) => {
            if e.contains("Unauthorized") {
                json_response(403, json!({"error": e}))
            } else {
                json_response(500, json!({"error": e}))
            }
        }
    }
}

#[derive(Deserialize)]
struct TopicStatusPayload {
    email_address: String,
}

#[spacetimedb::http::handler]
fn topic_status_handler(ctx: &mut HandlerContext, request: HttpRequest) -> HttpResponse {
    let token = match request
        .headers()
        .get("authorization")
        .and_then(|hv| hv.to_str().ok())
        .and_then(|s| {
            s.strip_prefix("Bearer ")
                .or_else(|| s.strip_prefix("bearer "))
        })
        .map(|s| s.trim().to_string())
    {
        Some(t) => t,
        None => return json_response(401, json!({"error":"missing Authorization bearer token"})),
    };
    if !token_has_permission(ctx, &token, "sync-user") {
        return json_response(403, json!({"error":"forbidden"}));
    }

    let body_bytes: Vec<u8> = request.into_body().into_bytes().into();
    let payload: TopicStatusPayload = match serde_json::from_slice(&body_bytes) {
        Ok(p) => p,
        Err(_) => return json_response(400, json!({"error":"invalid JSON"})),
    };
    let provisioned = ctx.with_tx(|tx| {
        tx.db
            .message_topics()
            .email_address()
            .find(&payload.email_address)
            .is_some_and(|topic| topic.app_password_id.is_some())
    });

    json_response(
        200,
        json!({
            "email_address": payload.email_address,
            "provisioned": provisioned
        }),
    )
}

#[derive(Deserialize)]
struct TopicSyncPayload {
    action: String,
    topic: Option<TopicSyncData>,
    // Backwards compatibility alias during cutover
    category: Option<TopicSyncData>,
    #[serde(default)]
    create_if_missing: bool,
}

#[spacetimedb::http::handler]
fn topic_sync_handler(ctx: &mut HandlerContext, request: HttpRequest) -> HttpResponse {
    let token = match request
        .headers()
        .get("authorization")
        .and_then(|hv| hv.to_str().ok())
        .and_then(|s| {
            s.strip_prefix("Bearer ")
                .or_else(|| s.strip_prefix("bearer "))
        })
        .map(|s| s.trim().to_string())
    {
        Some(t) => t,
        None => return json_response(401, json!({"error":"missing Authorization bearer token"})),
    };
    if !token_has_permission(ctx, &token, "sync-user") {
        return json_response(403, json!({"error":"forbidden"}));
    }

    let body_bytes: Vec<u8> = request.into_body().into_bytes().into();
    let payload: TopicSyncPayload = match serde_json::from_slice(&body_bytes) {
        Ok(p) => p,
        Err(_) => return json_response(400, json!({"error":"invalid JSON"})),
    };

    let topic_data = match payload.topic.or(payload.category) {
        Some(d) => d,
        None => return json_response(400, json!({"error":"missing topic in payload"})),
    };

    match payload.action.as_str() {
        "upsert" => {
            let topic = &topic_data;
            let visibility = match TopicVisibility::parse(&topic.visibility) {
                Ok(v) => v,
                Err(e) => {
                    return json_response(
                        400,
                        json!({"error": format!("Invalid topic visibility: {}", e)}),
                    );
                }
            };
            let default_perm = match &topic.default_permission {
                Some(p) => match SubscriptionPermission::parse(p) {
                    Ok(perm) => perm,
                    Err(e) => {
                        return json_response(
                            400,
                            json!({"error": format!("Invalid topic default_permission: {}", e)}),
                        );
                    }
                },
                None => SubscriptionPermission::Read,
            };

            let needs_provisioning = ctx.with_tx(|tx| {
                match tx
                    .db
                    .message_topics()
                    .email_address()
                    .find(&topic.email_address)
                {
                    None => true,
                    Some(existing) => existing.app_password_id.is_none(),
                }
            });

            if needs_provisioning && !payload.create_if_missing {
                return json_response(
                    200,
                    json!({
                        "status": "skipped",
                        "reason": "topic is not provisioned",
                        "email_address": topic.email_address
                    }),
                );
            }

            if needs_provisioning {
                if let Err(err) = provision_stalwart_topic_mailbox(
                    ctx,
                    &topic.name,
                    &topic.email_address,
                    &topic.description,
                    visibility,
                    default_perm,
                ) {
                    log::error!(
                        "Failed to provision Stalwart mailbox for topic '{}': {}",
                        topic.email_address,
                        err
                    );
                    return json_response(
                        500,
                        json!({"error": format!("Failed to provision topic: {}", err)}),
                    );
                }
            } else {
                // Topic already has an app password; update editable metadata if changed
                ctx.with_tx(|tx| {
                    if let Some(existing) = tx
                        .db
                        .message_topics()
                        .email_address()
                        .find(&topic.email_address)
                    {
                        let mut updated = MessageTopic {
                            name: topic.name.clone(),
                            description: topic.description.clone(),
                            visibility,
                            ..existing
                        };
                        if topic.default_permission.is_some() {
                            updated.default_permission = default_perm;
                        }
                        tx.db.message_topics().id().update(updated);
                    }
                });
            }

            if let Some(categories) = &topic.categories {
                let topic_id = ctx.with_tx(|tx| {
                    tx.db
                        .message_topics()
                        .email_address()
                        .find(&topic.email_address)
                        .map(|c| c.id)
                });
                if let Some(topic_id) = topic_id {
                    let res = ctx.with_tx(|tx| {
                        crate::reducers::topics::sync_topic_categories(
                            tx,
                            topic_id,
                            categories.clone(),
                        )
                    });
                    if let Err(err) = res {
                        log::error!(
                            "Failed to sync categories for topic '{}': {}",
                            topic.email_address,
                            err
                        );
                    }
                }
            }

            json_response(
                200,
                json!({
                    "status": "success",
                    "action": "upsert",
                    "email_address": topic.email_address
                }),
            )
        }
        _ => json_response(
            400,
            json!({"error": format!("unsupported action '{}'", payload.action)}),
        ),
    }
}

#[derive(Deserialize)]
struct UserSyncReconcilePayload {
    active_external_ids: Vec<String>,
}

#[spacetimedb::http::handler]
fn user_sync_reconcile_handler(ctx: &mut HandlerContext, request: HttpRequest) -> HttpResponse {
    let token = match request
        .headers()
        .get("authorization")
        .and_then(|hv| hv.to_str().ok())
        .and_then(|s| {
            s.strip_prefix("Bearer ")
                .or_else(|| s.strip_prefix("bearer "))
        })
        .map(|s| s.trim().to_string())
    {
        Some(t) => t,
        None => return json_response(401, json!({"error":"missing Authorization bearer token"})),
    };
    if !token_has_permission(ctx, &token, "sync-user") {
        return json_response(403, json!({"error":"forbidden"}));
    }

    let body_bytes: Vec<u8> = request.into_body().into_bytes().into();
    let payload: UserSyncReconcilePayload = match serde_json::from_slice(&body_bytes) {
        Ok(p) => p,
        Err(_) => return json_response(400, json!({"error":"invalid JSON"})),
    };

    let result = ctx.with_tx(|tx| do_reconcile_users(tx, &payload.active_external_ids));

    match result {
        Ok(res) => json_response(
            200,
            json!({
                "status": "success",
                "flagged_deleted": res.flagged_deleted,
                "reactivated": res.reactivated,
                "total_active_idp": res.total_active_idp,
            }),
        ),
        Err(e) => {
            if e.contains("Zero-User Abort") || e.contains("Threshold guard triggered") {
                json_response(422, json!({"error": e}))
            } else {
                json_response(500, json!({"error": e}))
            }
        }
    }
}

#[spacetimedb::http::router]
fn router() -> Router {
    Router::new()
        .post("/mta-hook", mta_hook_handler)
        .post("/user-sync", user_sync_handler)
        .post("/user-sync-reconcile", user_sync_reconcile_handler)
        .post("/topic-status", topic_status_handler)
        .post("/topic-sync", topic_sync_handler)
        .post(
            "/mailing-list/unsubscribe",
            mailing_list_unsubscribe_handler,
        )
        .get(
            "/mailing-list/unsubscribe",
            mailing_list_unsubscribe_handler,
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retain_provisioned_topics_skips_missing_and_unprovisioned_entries() {
        let mut topics: Vec<TopicSyncData> = serde_json::from_str(
            r#"[
                {"name":"VP Nord","email_address":"vp-nord@example.org","description":""},
                {"name":"VP Süd","email_address":"vp-sued@example.org","description":""}
            ]"#,
        )
        .expect("valid topic list");
        let provisioned = HashSet::from(["vp-nord@example.org".to_string()]);

        let skipped = retain_provisioned_topics(&mut topics, &provisioned);

        assert_eq!(skipped, vec!["vp-sued@example.org"]);
        assert_eq!(topics.len(), 1);
        assert_eq!(topics[0].email_address, "vp-nord@example.org");
    }

    #[test]
    fn user_sync_payload_does_not_create_topics_by_default() {
        let payload: UserSyncPayload =
            serde_json::from_str(r#"{"action":"upsert","user":{"external_id":"123","emails":[]}}"#)
                .expect("valid user sync payload");

        assert!(!payload.create_missing_topics);
    }

    #[test]
    fn user_sync_payload_can_explicitly_allow_topic_creation() {
        let payload: UserSyncPayload = serde_json::from_str(
            r#"{"action":"upsert","create_missing_topics":true,"user":{"external_id":"123","emails":[]}}"#,
        )
        .expect("valid user sync payload");

        assert!(payload.create_missing_topics);
    }

    #[test]
    fn topic_sync_payload_does_not_create_topics_by_default() {
        let payload: TopicSyncPayload = serde_json::from_str(
            r#"{"action":"upsert","topic":{"name":"VP Nord","email_address":"vp-nord@example.org","description":""}}"#,
        )
        .expect("valid topic sync payload");

        assert!(!payload.create_if_missing);
    }

    #[test]
    fn topic_sync_payload_can_explicitly_allow_topic_creation() {
        let payload: TopicSyncPayload = serde_json::from_str(
            r#"{"action":"upsert","create_if_missing":true,"topic":{"name":"VP Nord","email_address":"vp-nord@example.org","description":""}}"#,
        )
        .expect("valid topic sync payload");

        assert!(payload.create_if_missing);
    }

    #[test]
    fn test_parse_unsubscribe_token_rfc8058_success() {
        let token = parse_unsubscribe_token(
            "POST",
            Some("token=test-sub-token-123"),
            b"List-Unsubscribe=One-Click",
        )
        .expect("should parse valid RFC 8058 request");
        assert_eq!(token, "test-sub-token-123");
    }

    #[test]
    fn test_parse_unsubscribe_token_rfc8058_with_whitespace_newlines() {
        let token = parse_unsubscribe_token(
            "POST",
            Some("token=test-token"),
            b"List-Unsubscribe=One-Click\r\n",
        )
        .expect("should trim whitespace/newlines");
        assert_eq!(token, "test-token");
    }

    #[test]
    fn test_parse_unsubscribe_token_url_encoded() {
        let token = parse_unsubscribe_token(
            "POST",
            Some("token=sub%2B123%2Fxyz"),
            b"List-Unsubscribe=One-Click",
        )
        .expect("should decode url encoded token");
        assert_eq!(token, "sub+123/xyz");
    }

    #[test]
    fn test_parse_unsubscribe_token_multiple_query_params() {
        let token = parse_unsubscribe_token(
            "POST",
            Some("foo=bar&token=target-token&baz=qux"),
            b"List-Unsubscribe=One-Click",
        )
        .expect("should extract token among multiple query params");
        assert_eq!(token, "target-token");
    }

    #[test]
    fn test_parse_unsubscribe_token_invalid_payload() {
        let err = parse_unsubscribe_token("POST", Some("token=test-token"), b"Invalid-Body")
            .expect_err("should reject invalid body for RFC 8058");
        assert_eq!(err, (400, "invalid one-click payload"));
    }

    #[test]
    fn test_parse_unsubscribe_token_json_body_fallback() {
        let token = parse_unsubscribe_token("POST", None, b"{\"token\": \"json-token-abc\"}")
            .expect("should accept valid JSON body when query param is absent");
        assert_eq!(token, "json-token-abc");
    }

    #[test]
    fn test_parse_unsubscribe_token_missing_token() {
        let err = parse_unsubscribe_token("POST", None, b"List-Unsubscribe=One-Click")
            .expect_err("should reject when token is missing from both query and JSON");
        assert_eq!(err, (400, "missing token query parameter"));
    }

    #[test]
    fn test_parse_unsubscribe_token_method_not_allowed() {
        let err = parse_unsubscribe_token(
            "GET",
            Some("token=test-token"),
            b"List-Unsubscribe=One-Click",
        )
        .expect_err("should reject non-POST request");
        assert_eq!(err, (405, "method not allowed"));
    }

    #[test]
    fn test_query_param_token_from_query() {
        assert_eq!(
            query_param_token_from_query(Some("token=sub-123")),
            Some("sub-123".to_string())
        );
        assert_eq!(
            query_param_token_from_query(Some("foo=bar&token=sub-456&baz=qux")),
            Some("sub-456".to_string())
        );
        assert_eq!(query_param_token_from_query(Some("token=")), None);
        assert_eq!(query_param_token_from_query(None), None);
    }

    #[test]
    fn test_evaluate_connect_stage_blocked_ip() {
        let resp = evaluate_connect_stage(true);
        assert!(matches!(
            resp.action,
            stalwart_mta_hook_types::Action::Reject
        ));
        let smtp = resp.response.expect("SMTP response present");
        assert_eq!(smtp.status, Some(550));
        assert_eq!(smtp.message, Some("IP blocked".to_string()));
        assert!(resp.modifications.is_empty());
    }

    #[test]
    fn test_evaluate_connect_stage_allowed_ip() {
        let resp = evaluate_connect_stage(false);
        assert!(matches!(
            resp.action,
            stalwart_mta_hook_types::Action::Accept
        ));
        assert!(resp.response.is_none());
        assert!(resp.modifications.is_empty());
    }
}
