use std::{collections::HashMap, sync::OnceLock};

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use mail_builder::{
    MessageBuilder,
    headers::{date::Date, raw::Raw},
};
use mail_parser::{HeaderForm, MessageParser, PartKind};
use regex::Regex;

const DELIVERY_HEADER: &str = "X-SolaWi-Delivery-ID";
const REPLY_SUBJECT_PREFIXES: &[&str] = &[
    "re",
    "aw",
    "antwort",
    "antw",
    "sv",
    "svar",
    "vs",
    "vastaus",
    "odp",
    "odg",
    "ynt",
    "rep",
    "rép",
    "r",
    "回复",
    "答复",
    "ответ",
];
const FORWARD_SUBJECT_PREFIXES: &[&str] = &[
    "fwd",
    "fw",
    "forward",
    "wg",
    "weitergeleitet",
    "weiterleitung",
    "tr",
    "enc",
    "rv",
    "inoltro",
    "i",
    "vb",
    "videresendt",
    "doorst",
    "pd",
    "ilt",
];

pub(super) fn compose_mail(
    from: &str,
    recipient: &str,
    topic_name: &str,
    from_display_name: Option<&str>,
    subject: &str,
    message_id: &str,
    delivery_id: &str,
    unsubscribe_url: &str,
    headers_raw: &str,
    body_raw: &str,
    date_header: Option<&str>,
    date_timestamp_seconds: i64,
) -> Result<Vec<u8>, String> {
    if !valid_address(from) || !valid_address(recipient) {
        return Err("The sender or recipient address is not a valid mailbox address".to_string());
    }
    let (mime_headers, mime_body, in_reply_to, references) =
        prepare_mime_entity(headers_raw, body_raw)?;
    let subject = list_subject(topic_name, subject);
    let from_name = safe_header(
        from_display_name
            .filter(|name| !name.trim().is_empty())
            .unwrap_or(topic_name),
    )
    .trim()
    .to_string();
    let mut builder = MessageBuilder::new()
        .from((from_name, from.to_string()))
        .to(recipient)
        .reply_to(from)
        .subject(subject)
        .header("Message-ID", Raw::new(message_id.to_string()))
        .header(DELIVERY_HEADER, Raw::new(delivery_id.to_string()))
        .header(
            "List-Id",
            Raw::new(format!("{} <{}>", safe_header(topic_name), from)),
        )
        .header("List-Post", Raw::new(format!("<mailto:{from}>")))
        .header(
            "List-Unsubscribe",
            Raw::new(format!(
                "<mailto:{from}?subject=unsubscribe>, <{}>",
                safe_header(unsubscribe_url)
            )),
        )
        .header(
            "List-Unsubscribe-Post",
            Raw::new("List-Unsubscribe=One-Click"),
        )
        .header("Precedence", Raw::new("list"))
        .header("Sender", Raw::new(from.to_string()))
        .header("X-Mailing-List", Raw::new(safe_header(topic_name)))
        .header("X-BeenThere", Raw::new(from.to_string()));
    builder = if let Some(date) = date_header.filter(|date| !date.trim().is_empty()) {
        builder.header("Date", Raw::new(safe_header(date)))
    } else {
        builder.header("Date", Date::new(date_timestamp_seconds))
    };
    if let Some(in_reply_to) = in_reply_to {
        builder = builder.header("In-Reply-To", Raw::new(in_reply_to));
    }
    if let Some(references) = references {
        builder = builder.header("References", Raw::new(references));
    }

    // mail-builder owns address/header formatting; the existing MIME entity is
    // appended byte-for-byte after its top-level MIME headers are restored.
    let formatted = builder
        .text_body(String::new())
        .write_to_string()
        .map_err(|error| format!("Could not compose RFC 5322 headers: {error}"))?;
    let generated_headers = formatted
        .split_once("\r\n\r\n")
        .map(|(headers, _)| headers)
        .ok_or_else(|| "mail-builder omitted the RFC 5322 header/body separator".to_string())?;
    let mut output = strip_generated_mime_headers(generated_headers);
    if !output.is_empty() {
        output.push_str("\r\n");
    }
    for line in mime_headers.split("\r\n").filter(|line| !line.is_empty()) {
        output.push_str(line);
        output.push_str("\r\n");
    }
    output.push_str("\r\n");
    let mut bytes = output.into_bytes();
    bytes.extend_from_slice(&mime_body);
    Ok(bytes)
}

pub(super) fn message_id_for_source(
    inbound_message_id: Option<&str>,
    mail_message_id: u64,
    domain: &str,
) -> String {
    if let Some(message_ids) = inbound_message_id.and_then(parse_message_id_tokens)
        && message_ids.len() == 1
    {
        return format!("<{}>", message_ids[0]);
    }

    let domain = if valid_message_id_domain(domain) {
        domain
    } else {
        "localhost"
    };
    let hash = blake3::hash(format!("mail-message:{mail_message_id}").as_bytes()).to_hex();
    format!("<{hash}@{domain}>")
}

// Extract only validated IDs so comments or other surrounding text are never emitted.
fn parse_message_id_tokens(value: &str) -> Option<Vec<String>> {
    if !value.contains('<') || !value.contains('>') {
        return None;
    }
    let parsed = HeaderForm::MessageIds.parse(value.as_bytes());
    let ids = parsed.value().as_text_list()?;
    let ids: Vec<String> = ids.iter().map(str::to_string).collect();
    if ids.is_empty() || ids.iter().any(|id| !valid_message_id_token(id)) {
        return None;
    }
    Some(ids)
}

fn valid_message_id_token(value: &str) -> bool {
    let Some((left, right)) = value.split_once('@') else {
        return false;
    };
    valid_dot_atom(left)
        && (valid_dot_atom(right)
            || (right.starts_with('[')
                && right.ends_with(']')
                && right.len() > 2
                && right[1..right.len() - 1]
                    .bytes()
                    .all(|byte| (33..=90).contains(&byte) || (94..=126).contains(&byte))))
}

fn valid_dot_atom(value: &str) -> bool {
    !value.is_empty()
        && value.split('.').all(|atom| {
            !atom.is_empty()
                && atom.bytes().all(|byte| {
                    byte.is_ascii_alphanumeric() || b"!#$%&'*+-/=?^_`{|}~".contains(&byte)
                })
        })
}

fn valid_message_id_domain(domain: &str) -> bool {
    !domain.is_empty()
        && domain.len() <= 253
        && domain.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && label
                    .as_bytes()
                    .first()
                    .is_some_and(u8::is_ascii_alphanumeric)
                && label
                    .as_bytes()
                    .last()
                    .is_some_and(u8::is_ascii_alphanumeric)
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
}

fn normalize_message_id_list(value: &str) -> Option<String> {
    let ids = parse_message_id_tokens(value)?;
    Some(
        ids.into_iter()
            .map(|id| format!("<{id}>"))
            .collect::<Vec<_>>()
            .join(" "),
    )
}

fn valid_address(value: &str) -> bool {
    !value.contains(['\r', '\n', ' ', '\t'])
        && value.split_once('@').is_some_and(|(local, domain)| {
            !local.is_empty()
                && domain.contains('.')
                && !domain.starts_with('.')
                && !domain.ends_with('.')
        })
}

fn list_subject(topic_name: &str, subject: &str) -> String {
    let topic_tag = format!("[{topic_name}]:");
    let topic_prefix = format!("{topic_tag} ");
    let mut remainder = subject;
    let mut has_forward_prefix = false;
    let mut has_reply_prefix = false;

    loop {
        if let Some(stripped) = strip_prefix_ignore_ascii_case(remainder, &topic_tag) {
            remainder = stripped.trim_start();
            continue;
        }
        if let Some((_, stripped)) = strip_subject_marker(remainder, FORWARD_SUBJECT_PREFIXES) {
            has_forward_prefix = true;
            remainder = stripped.trim_start();
            continue;
        }
        if let Some((_, stripped)) = strip_subject_marker(remainder, REPLY_SUBJECT_PREFIXES) {
            has_reply_prefix = true;
            remainder = stripped.trim_start();
            continue;
        }
        break;
    }

    let mut normalized = String::new();
    if has_forward_prefix {
        normalized.push_str("Fwd: ");
    }
    if has_reply_prefix {
        normalized.push_str("Re: ");
    }
    normalized.push_str(&topic_prefix);
    normalized.push_str(remainder);
    normalized
}

fn strip_prefix_ignore_ascii_case<'a>(value: &'a str, prefix: &str) -> Option<&'a str> {
    value
        .get(..prefix.len())
        .filter(|candidate| candidate.eq_ignore_ascii_case(prefix))
        .map(|_| &value[prefix.len()..])
}

fn strip_subject_marker<'a>(value: &'a str, known_prefixes: &[&str]) -> Option<(&'a str, &'a str)> {
    let colon = value.find(':')?;
    let marker = &value[..=colon];
    let name = value[..colon].trim_end_matches('.').to_lowercase();
    if known_prefixes.contains(&name.as_str()) {
        Some((marker, &value[colon + 1..]))
    } else {
        None
    }
}

fn safe_header(value: &str) -> String {
    value.replace(['\r', '\n'], " ")
}

fn token_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)sub-[0-9]+-[0-9a-f]{32}").expect("valid token regex"))
}

fn unsubscribe_url_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"(?i)(?:https?://|mailto:|/)[^\s<>\"']*sub-[0-9]+-[0-9a-f]{32}[^\s<>\"']*"#)
            .expect("valid unsubscribe URL regex")
    })
}

fn unsubscribe_anchor_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"(?is)<a\b[^>]*\bhref\s*=\s*[\"'][^\"']*sub-[0-9]+-[0-9a-f]{32}[^\"']*[\"'][^>]*>.*?</a\s*>"#)
            .expect("valid unsubscribe anchor regex")
    })
}

fn clean_unsubscribe_content(value: &str) -> String {
    let without_links = unsubscribe_anchor_re().replace_all(value, "");
    let without_urls = unsubscribe_url_re().replace_all(&without_links, "");
    token_re().replace_all(&without_urls, "").into_owned()
}

fn prepare_mime_entity(
    headers_raw: &str,
    body_raw: &str,
) -> Result<(String, Vec<u8>, Option<String>, Option<String>), String> {
    let original_headers: Vec<(String, String)> = if headers_raw.trim().is_empty() {
        Vec::new()
    } else {
        serde_json::from_str(headers_raw)
            .map_err(|error| format!("Malformed canonical headers: {error}"))?
    };
    let mut entity = String::new();
    let mut has_content_type = false;
    let mut has_mime_version = false;
    let mut in_reply_to = None;
    let mut references = None;
    let mut saw_in_reply_to = false;
    let mut saw_references = false;
    for (name, value) in original_headers {
        let lower_name = name.to_ascii_lowercase();
        if lower_name == "in-reply-to" && !saw_in_reply_to {
            in_reply_to = normalize_message_id_list(&value);
            saw_in_reply_to = true;
            continue;
        }
        if lower_name == "references" && !saw_references {
            references = normalize_message_id_list(&value);
            saw_references = true;
            continue;
        }
        if lower_name == "mime-version" || lower_name.starts_with("content-") {
            if lower_name == "content-type" {
                has_content_type = true;
            }
            if lower_name == "mime-version" {
                has_mime_version = true;
            }
            entity.push_str(&safe_header(name.trim()));
            entity.push_str(": ");
            let value = if lower_name == "content-type" {
                value
            } else {
                clean_unsubscribe_content(&value)
            };
            entity.push_str(&safe_header(value.trim()));
            entity.push_str("\r\n");
        }
    }
    if !has_mime_version {
        entity.push_str("MIME-Version: 1.0\r\n");
    }
    if !has_content_type {
        entity.push_str("Content-Type: text/plain; charset=utf-8\r\n");
    }
    entity.push_str("\r\n");
    entity.push_str(body_raw);

    let parsed = MessageParser::default()
        .parse(entity.as_bytes())
        .ok_or_else(|| "Could not parse the canonical MIME entity".to_string())?;
    let mut cleaned_text_parts = HashMap::new();
    for part in parsed.parts() {
        if !part.in_text_body() && !part.in_html_body() {
            continue;
        }
        let is_html = matches!(part.kind(), PartKind::Html);
        if !matches!(part.kind(), PartKind::Text | PartKind::Html) {
            continue;
        }
        let Some((text, problems)) = part.text_checked() else {
            continue;
        };
        let cleaned = clean_unsubscribe_content(&text);
        if cleaned != text {
            if !problems.is_empty() {
                return Err("Cannot safely clean an incorrectly encoded MIME text part".to_string());
            }
            cleaned_text_parts.insert(part.id(), (cleaned, is_html));
        }
    }

    let mut patches = Vec::new();
    for part in parsed.parts() {
        let id = part.id();
        let start = part.offset_header() as usize;
        let body_start = part.offset_body() as usize;
        let end = part.offset_end() as usize;
        if start > body_start || body_start > end || end > entity.len() {
            return Err("MIME parser returned invalid part offsets".to_string());
        }
        let cleaned_body = cleaned_text_parts.get(&id);
        let raw_headers = &entity.as_bytes()[start..body_start];
        let fields = parse_header_fields(
            std::str::from_utf8(raw_headers).map_err(|error| error.to_string())?,
        );
        let header_needs_cleaning = fields.iter().any(|(name, value)| {
            !(name.eq_ignore_ascii_case("content-type")
                && value.to_ascii_lowercase().starts_with("multipart/"))
                && clean_unsubscribe_content(value) != *value
        });
        if cleaned_body.is_none() && !header_needs_cleaning {
            continue;
        }
        let is_html = cleaned_body.is_some_and(|(_, is_html)| *is_html);
        let rewrite_body = cleaned_body.is_some();
        let new_headers = rewrite_mime_part_headers(raw_headers, rewrite_body, is_html)?;
        let mut replacement = new_headers.into_bytes();
        replacement.extend_from_slice(b"\r\n");
        patches.push((start, body_start, replacement));
        if let Some((cleaned, _)) = cleaned_body {
            patches.push((body_start, end, base64_mime_body(cleaned.as_bytes())));
        }
    }
    let mut entity_bytes = entity.into_bytes();
    patches.sort_by(|left, right| right.0.cmp(&left.0));
    for (start, end, replacement) in patches {
        entity_bytes.splice(start..end, replacement);
    }
    let entity = String::from_utf8(entity_bytes).map_err(|error| error.to_string())?;
    let (mime_headers, mime_body) = entity
        .split_once("\r\n\r\n")
        .ok_or_else(|| "Prepared MIME entity has no header/body separator".to_string())?;
    Ok((
        mime_headers.to_string(),
        mime_body.as_bytes().to_vec(),
        in_reply_to,
        references,
    ))
}

fn rewrite_mime_part_headers(
    raw_headers: &[u8],
    rewrite_body: bool,
    is_html: bool,
) -> Result<String, String> {
    let raw_headers = std::str::from_utf8(raw_headers).map_err(|error| error.to_string())?;
    let fields = parse_header_fields(raw_headers);
    let mut result = String::new();
    let mut saw_content_type = false;
    let mut saw_transfer_encoding = false;
    for (name, value) in fields {
        if name.eq_ignore_ascii_case("content-transfer-encoding") {
            if !saw_transfer_encoding {
                let value = if rewrite_body {
                    "base64".to_string()
                } else {
                    clean_unsubscribe_content(&value)
                };
                result.push_str("Content-Transfer-Encoding: ");
                result.push_str(&safe_header(&value));
                result.push_str("\r\n");
                saw_transfer_encoding = true;
            }
        } else if name.eq_ignore_ascii_case("content-type") {
            if !saw_content_type {
                let value = if rewrite_body {
                    content_type_with_utf8_charset(&clean_unsubscribe_content(&value), is_html)
                } else if value.to_ascii_lowercase().starts_with("multipart/") {
                    value
                } else {
                    clean_unsubscribe_content(&value)
                };
                result.push_str("Content-Type: ");
                result.push_str(&safe_header(&value));
                result.push_str("\r\n");
                saw_content_type = true;
            }
        } else {
            result.push_str(&name);
            result.push_str(": ");
            result.push_str(&safe_header(&clean_unsubscribe_content(&value)));
            result.push_str("\r\n");
        }
    }
    if rewrite_body && !saw_content_type {
        result.push_str(if is_html {
            "Content-Type: text/html; charset=utf-8\r\n"
        } else {
            "Content-Type: text/plain; charset=utf-8\r\n"
        });
    }
    if rewrite_body && !saw_transfer_encoding {
        result.push_str("Content-Transfer-Encoding: base64\r\n");
    }
    Ok(result)
}

fn parse_header_fields(raw_headers: &str) -> Vec<(String, String)> {
    let mut fields: Vec<(String, String)> = Vec::new();
    for line in raw_headers.trim_end_matches(['\r', '\n']).split("\r\n") {
        if line.is_empty() {
            continue;
        }
        if line.starts_with(' ') || line.starts_with('\t') {
            if let Some((_, value)) = fields.last_mut() {
                value.push(' ');
                value.push_str(line.trim());
            }
        } else if let Some((name, value)) = line.split_once(':') {
            fields.push((name.trim().to_string(), value.trim().to_string()));
        }
    }
    fields
}

fn content_type_with_utf8_charset(value: &str, is_html: bool) -> String {
    let mut segments = value.split(';');
    let media_type = segments.next().unwrap_or_default().trim();
    let media_type = if media_type.contains('/') {
        media_type.to_string()
    } else if is_html {
        "text/html".to_string()
    } else {
        "text/plain".to_string()
    };
    let parameters = segments
        .map(str::trim)
        .filter(|parameter| {
            parameter
                .split_once('=')
                .is_none_or(|(name, _)| !name.trim().eq_ignore_ascii_case("charset"))
        })
        .collect::<Vec<_>>();
    if parameters.is_empty() {
        format!("{media_type}; charset=utf-8")
    } else {
        format!("{media_type}; {}; charset=utf-8", parameters.join("; "))
    }
}

fn base64_mime_body(bytes: &[u8]) -> Vec<u8> {
    let encoded = BASE64.encode(bytes);
    let mut wrapped = Vec::with_capacity(encoded.len() + encoded.len() / 76 * 2);
    for (index, line) in encoded.as_bytes().chunks(76).enumerate() {
        if index > 0 {
            wrapped.extend_from_slice(b"\r\n");
        }
        wrapped.extend_from_slice(line);
    }
    wrapped
}

fn strip_generated_mime_headers(headers: &str) -> String {
    let mut result = String::new();
    let mut keep_current = true;
    for line in headers.split("\r\n").filter(|line| !line.is_empty()) {
        if line.starts_with(' ') || line.starts_with('\t') {
            if keep_current {
                result.push_str(line);
                result.push_str("\r\n");
            }
            continue;
        }
        let name = line
            .split_once(':')
            .map(|(name, _)| name.trim())
            .unwrap_or("");
        keep_current = !matches!(
            name.to_ascii_lowercase().as_str(),
            "content-type" | "content-transfer-encoding" | "mime-version"
        );
        if keep_current {
            result.push_str(line);
            result.push_str("\r\n");
        }
    }
    result.trim_end_matches("\r\n").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_valid_inbound_message_ids_and_generates_stable_fallbacks() {
        assert_eq!(
            message_id_for_source(
                Some(" <original@example.org> (original message) "),
                12,
                "list.example.org"
            ),
            "<original@example.org>"
        );

        let first = message_id_for_source(None, 12, "list.example.org");
        let retry = message_id_for_source(Some("not a message id"), 12, "list.example.org");
        assert_eq!(first, retry);
        assert_ne!(first, message_id_for_source(None, 13, "list.example.org"));
        assert!(first.ends_with("@list.example.org>"));
        assert!(
            message_id_for_source(None, 12, "bad domain\r\nBcc: victim@example.org")
                .ends_with("@localhost>")
        );
    }

    #[test]
    fn preserves_valid_threading_headers_on_list_deliveries() {
        let headers = serde_json::json!([
            ["In-Reply-To", "<parent@example.org>"],
            ["References", "<root@example.org> <parent@example.org>"]
        ])
        .to_string();
        let composed = compose_mail(
            "list@example.org",
            "member@example.org",
            "List",
            None,
            "Re: Topic",
            "<reply@example.org>",
            "delivery-1",
            "",
            &headers,
            "Hello\r\n",
            None,
            1_700_000_000,
        )
        .unwrap();
        let message = String::from_utf8(composed).unwrap();

        assert!(message.contains("Message-ID: <reply@example.org>"));
        assert!(message.contains("In-Reply-To: <parent@example.org>"));
        assert!(message.contains("References: <root@example.org> <parent@example.org>"));
    }

    #[test]
    fn parses_comments_and_adjacent_message_ids_for_threading() {
        let headers = serde_json::json!([
            ["In-Reply-To", "<parent@example.org> (parent)"],
            ["References", "<root@example.org><parent@example.org>"]
        ])
        .to_string();
        let composed = compose_mail(
            "list@example.org",
            "member@example.org",
            "List",
            None,
            "Re: Topic",
            "<reply@example.org>",
            "delivery-1",
            "",
            &headers,
            "Hello\r\n",
            None,
            1_700_000_000,
        )
        .unwrap();
        let message = String::from_utf8(composed).unwrap();

        assert!(message.contains("In-Reply-To: <parent@example.org>"));
        assert!(message.contains("References: <root@example.org> <parent@example.org>"));
    }

    #[test]
    fn normalizes_extracted_ids_without_echoing_surrounding_text() {
        let headers = serde_json::json!([[
            "In-Reply-To",
            "<parent@example.org> (parent)\r\nBcc: victim@example.org"
        ]])
        .to_string();
        let composed = compose_mail(
            "list@example.org",
            "member@example.org",
            "List",
            None,
            "Re: Topic",
            "<reply@example.org>",
            "delivery-1",
            "",
            &headers,
            "Hello\r\n",
            None,
            1_700_000_000,
        )
        .unwrap();
        let message = String::from_utf8(composed).unwrap();

        assert!(message.contains("In-Reply-To: <parent@example.org>"));
        assert!(!message.contains("Bcc: victim@example.org"));
    }

    #[test]
    fn omits_invalid_threading_headers_instead_of_guessing_from_subject() {
        let headers = serde_json::json!([
            ["In-Reply-To", "not a message id"],
            ["References", "a matching subject is not a message id"]
        ])
        .to_string();
        let composed = compose_mail(
            "list@example.org",
            "member@example.org",
            "List",
            None,
            "Re: Existing subject",
            "<new-root@example.org>",
            "delivery-1",
            "",
            &headers,
            "Hello\r\n",
            None,
            1_700_000_000,
        )
        .unwrap();
        let headers = String::from_utf8(composed)
            .unwrap()
            .split("\r\n\r\n")
            .next()
            .unwrap()
            .to_string();

        assert!(!headers.contains("In-Reply-To:"));
        assert!(!headers.contains("References:"));
    }

    #[test]
    fn strips_old_unsubscribe_tokens_without_losing_multipart_attachments() {
        let token = "sub-17-0123456789abcdef0123456789abcdef";
        let headers = serde_json::json!([
            ["MIME-Version", "1.0"],
            ["Content-Type", "multipart/mixed; boundary=\"mixed\""]
        ])
        .to_string();
        let body = format!(
            "--mixed\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nHello https://list.example/unsubscribe?token={token}\r\n--mixed\r\nContent-Type: application/octet-stream\r\nContent-Transfer-Encoding: base64\r\nContent-Disposition: attachment; filename=\"x.bin\"\r\n\r\nAAECAw==\r\n--mixed--\r\n"
        );
        let composed = compose_mail(
            "list@example.org",
            "member@example.org",
            "List",
            None,
            "Subject",
            "<id@example.org>",
            "delivery-1",
            "https://list.example/unsubscribe?token=sub-1-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            &headers,
            &body,
            None,
            1_700_000_000,
        )
        .unwrap();
        let parsed = MessageParser::default().parse(&composed).unwrap();
        assert!(String::from_utf8_lossy(&composed).contains("X-SolaWi-Delivery-ID: delivery-1"));
        assert!(parsed.attachments().next().is_some());
        assert!(!String::from_utf8_lossy(&composed).contains(token));
    }

    #[test]
    fn removes_repeated_topic_prefixes_after_reply_prefixes() {
        let composed = compose_mail(
            "it-ag@example.org",
            "member@example.org",
            "IT AG",
            None,
            "[IT AG]: Re: [IT AG]: Testmail an die Liste",
            "<id@example.org>",
            "delivery-1",
            "",
            "[]",
            "Hello\r\n",
            None,
            1_700_000_000,
        )
        .unwrap();
        let parsed = MessageParser::default().parse(&composed).unwrap();

        assert_eq!(parsed.subject(), Some("Re: [IT AG]: Testmail an die Liste"));
    }

    #[test]
    fn keeps_only_one_reply_marker_when_composing_list_subject() {
        let composed = compose_mail(
            "it-ag@example.org",
            "member@example.org",
            "IT AG",
            None,
            "[IT AG]: Re: RE: AW: [IT AG]: Testmail an die Liste",
            "<id@example.org>",
            "delivery-1",
            "",
            "[]",
            "Hello\r\n",
            None,
            1_700_000_000,
        )
        .unwrap();
        let parsed = MessageParser::default().parse(&composed).unwrap();

        assert_eq!(parsed.subject(), Some("Re: [IT AG]: Testmail an die Liste"));
    }

    #[test]
    fn deduplicates_topic_tag_after_inbound_reader_trims_empty_subject() {
        let empty_subject = list_subject("IT AG", "");
        let inbound_subject = crate::services::mta::envelope_parser::extract_header(
            &[("Subject".to_string(), empty_subject)],
            "subject",
        )
        .unwrap();

        assert_eq!(inbound_subject, "[IT AG]:");
        assert_eq!(
            list_subject("IT AG", &format!("Re: {inbound_subject}")),
            "Re: [IT AG]: "
        );
    }

    #[test]
    fn orders_and_deduplicates_forward_and_reply_prefixes() {
        let composed = compose_mail(
            "it-ag@example.org",
            "member@example.org",
            "IT AG",
            None,
            "FW: Fwd: AW: Re: [IT AG]: Fwd: Testmail an die Liste",
            "<id@example.org>",
            "delivery-1",
            "",
            "[]",
            "Hello\r\n",
            None,
            1_700_000_000,
        )
        .unwrap();
        let parsed = MessageParser::default().parse(&composed).unwrap();

        assert_eq!(
            parsed.subject(),
            Some("Fwd: Re: [IT AG]: Testmail an die Liste")
        );
    }

    #[test]
    fn recognizes_common_localized_reply_and_forward_prefixes() {
        for marker in ["Antwort:", "Antw.:", "Sv:", "Odp:", "Ynt:", "Rép:"] {
            assert_eq!(
                list_subject("IT AG", &format!("{marker} Re: [IT AG]: Thema")),
                "Re: [IT AG]: Thema",
                "reply marker {marker} should be recognized"
            );
        }
        for marker in ["Weitergeleitet:", "TR:", "Enc:", "RV:", "Inoltro:"] {
            assert_eq!(
                list_subject("IT AG", &format!("{marker} Fwd: [IT AG]: Thema")),
                "Fwd: [IT AG]: Thema",
                "forward marker {marker} should be recognized"
            );
        }
    }

    #[test]
    fn falls_back_to_topic_name_without_sender_display_name() {
        let composed = compose_mail(
            "schuhlemitmachen@uhle.cloud",
            "member@example.org",
            "SchUhleMitmachen",
            None,
            "Subject",
            "<id@example.org>",
            "delivery-1",
            "",
            "[]",
            "Hello\r\n",
            None,
            1_700_000_000,
        )
        .unwrap();
        let parsed = MessageParser::default().parse(&composed).unwrap();
        let from = parsed.from().unwrap().first().unwrap();

        assert_eq!(from.name(), Some("SchUhleMitmachen"));
        assert_eq!(from.address(), Some("schuhlemitmachen@uhle.cloud"));
    }

    #[test]
    fn uses_sender_display_name_and_keeps_list_address_and_reply_target() {
        let composed = compose_mail(
            "it-ag@example.org",
            "member@example.org",
            "IT AG",
            Some("Elke Flegel"),
            "Subject",
            "<id@example.org>",
            "delivery-1",
            "",
            "[]",
            "Hello\r\n",
            None,
            1_700_000_000,
        )
        .unwrap();
        let message = String::from_utf8(composed).unwrap();
        let parsed = MessageParser::default().parse(message.as_bytes()).unwrap();
        let from = parsed.from().unwrap().first().unwrap();

        assert_eq!(from.name(), Some("Elke Flegel"));
        assert_eq!(from.address(), Some("it-ag@example.org"));
        assert!(message.contains("Reply-To: <it-ag@example.org>"));
    }

    #[test]
    fn separates_date_from_mime_headers_and_trims_mime_whitespace() {
        let headers = serde_json::json!([
            ["MIME-Version", "  1.0  "],
            ["Content-Type", " text/plain; charset=UTF-8  "],
            ["Content-Language", " en-US, de-DE  "],
            ["Content-Transfer-Encoding", " 7bit "]
        ])
        .to_string();
        let composed = compose_mail(
            "list@example.org",
            "member@example.org",
            "List",
            None,
            "Subject",
            "<id@example.org>",
            "delivery-1",
            "",
            &headers,
            "Hello\r\n",
            Some("Sun, 8 Nov 2026 12:25:07 +0100"),
            1_794_132_307,
        )
        .unwrap();
        let message = String::from_utf8(composed).unwrap();
        let headers = message.split("\r\n\r\n").next().unwrap();
        let lines: Vec<_> = headers.split("\r\n").collect();

        let date_index = lines
            .iter()
            .position(|line| *line == "Date: Sun, 8 Nov 2026 12:25:07 +0100")
            .unwrap();
        assert_eq!(lines[date_index + 1], "MIME-Version: 1.0");
        assert!(lines.contains(&"Content-Type: text/plain; charset=UTF-8"));
        assert!(lines.contains(&"Content-Language: en-US, de-DE"));
        assert!(lines.contains(&"Content-Transfer-Encoding: 7bit"));
        assert!(lines.iter().all(|line| !line.ends_with(' ')));
    }

    #[test]
    fn rejects_header_injection_in_addresses() {
        assert!(
            compose_mail(
                "list@example.org",
                "victim@example.org\r\nBcc: other@example.org",
                "List",
                None,
                "Subject",
                "<id@example.org>",
                "delivery",
                "",
                "[]",
                "body",
                None,
                1_700_000_000
            )
            .is_err()
        );
    }
}
