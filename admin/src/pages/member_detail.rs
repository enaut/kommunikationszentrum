use ::dioxus::{
    logger::tracing::{error, info},
    prelude::*,
};
use dioxus_bootstrap_css::prelude::*;
use dioxus_i18n::tid;

use crate::module_bindings::dioxus::{
    use_reducer_admin_add_account_email_then, use_reducer_admin_add_subscription_then,
    use_reducer_register_admin_identity_then, use_reducer_remove_account_email_then,
    use_reducer_remove_subscription, use_reducer_update_account_config, use_subscription,
    use_table_visible_account_configs, use_table_visible_account_emails,
    use_table_visible_accounts, use_table_visible_admin_identities,
    use_table_visible_message_topics, use_table_visible_subscriptions,
};
use crate::module_bindings::{EmailSource, SubscriptionStatus};
use crate::pages::{is_active_subscription, topic::status_color};
use crate::router::use_is_admin;

#[derive(Clone, Copy, PartialEq)]
enum EmailSelection {
    Default,
    None,
    Selected(u64),
}

/// Admin-only detail and management page for one member.
#[component]
pub fn MemberDetailPage(account_id: u64, on_back: EventHandler<()>) -> Element {
    use_subscription(&[
        "SELECT * FROM visible_accounts",
        "SELECT * FROM visible_account_emails",
        "SELECT * FROM visible_message_topics",
        "SELECT * FROM visible_subscriptions",
        "SELECT * FROM visible_admin_identities",
        "SELECT * FROM visible_account_configs",
    ]);

    let is_admin = use_is_admin();
    let accounts = use_table_visible_accounts();
    let emails_table = use_table_visible_account_emails();
    let topics_table = use_table_visible_message_topics();
    let subscriptions_table = use_table_visible_subscriptions();
    let admin_identities = use_table_visible_admin_identities();
    let account_configs = use_table_visible_account_configs();

    let (add_email, add_email_result) = use_reducer_admin_add_account_email_then();
    let (remove_email, remove_email_result) = use_reducer_remove_account_email_then();
    let update_account_config = use_reducer_update_account_config();
    let (add_subscription, add_subscription_result) = use_reducer_admin_add_subscription_then();
    let remove_subscription = use_reducer_remove_subscription();
    let (register_admin, register_admin_result) = use_reducer_register_admin_identity_then();

    let mut show_admin_confirm = use_signal(|| false);
    let mut new_email = use_signal(String::new);
    let mut selected_topic_id = use_signal(|| 0_u64);
    let mut selected_email = use_signal(|| EmailSelection::Default);
    let mut is_adding_email = use_signal(|| false);
    let mut is_adding_subscription = use_signal(|| false);
    let mut is_removing_email = use_signal(|| false);
    let mut pending_email_removal: Signal<Option<(String, Option<String>)>> = use_signal(|| None);

    use_effect(move || {
        if let Some(result) = add_email_result() {
            is_adding_email.set(false);
            if result.is_ok() {
                new_email.set(String::new());
            }
        }
    });

    use_effect(move || {
        if let Some(result) = add_subscription_result() {
            is_adding_subscription.set(false);
            if result.is_ok() {
                selected_topic_id.set(0);
                selected_email.set(EmailSelection::Default);
            }
        }
    });

    {
        let update_account_config = update_account_config.clone();
        use_effect(move || {
            if let Some(result) = remove_email_result() {
                is_removing_email.set(false);
                if let Some((removed_email, primary_email)) = pending_email_removal() {
                    pending_email_removal.set(None);
                    if result.is_ok() {
                        selected_email.set(EmailSelection::None);

                        if let Some(query) = account_configs()
                            .into_iter()
                            .next()
                            .and_then(|config| config.member_search_query)
                        {
                            let normalized_query = query.to_lowercase();
                            if normalized_query.chars().count() >= 5
                                && removed_email.to_lowercase().contains(&normalized_query)
                            {
                                let (replacement_query, clear_search) = match primary_email {
                                    Some(email) => (Some(email), false),
                                    None => (None, true),
                                };
                                if let Err(error) = update_account_config(
                                    None,
                                    None,
                                    None,
                                    false,
                                    Some(0),
                                    None,
                                    replacement_query,
                                    clear_search,
                                    None,
                                    false,
                                    None,
                                    None,
                                    None,
                                    false,
                                ) {
                                    error!(
                                        "Failed to update member search after email removal: {error:?}"
                                    );
                                }
                            }
                        }
                    }
                }
            }
        });
    }

    if !is_admin {
        return rsx! {
            Container { fluid: true, class: "mt-4",
                Alert { color: Color::Danger, {tid!("members-admin-only")} }
            }
        };
    }

    let Some(account) = accounts()
        .into_iter()
        .find(|account| account.id == account_id)
    else {
        return rsx! {
            Container { fluid: true, class: "mt-4",
                Alert { color: Color::Warning, class: "mb-3", {tid!("members-detail-not-found")} }
                Button {
                    color: Color::Secondary,
                    onclick: move |_| on_back.call(()),
                    Icon { name: "arrow-left", class: "me-2" }
                    {tid!("members-detail-back")}
                }
            }
        };
    };

    let identity_hex = account.identity.to_string();
    let is_admin_identity = admin_identities()
        .iter()
        .any(|admin_identity| admin_identity.identity == account.identity);
    let account_emails: Vec<_> = emails_table()
        .into_iter()
        .filter(|email| email.account_id == account_id)
        .collect();
    let default_email_id = account_emails
        .iter()
        .find(|email| email.id == account.primary_email_id && email.is_verified)
        .or_else(|| account_emails.iter().find(|email| email.is_verified))
        .map(|email| email.id)
        .unwrap_or(0);
    let effective_email_id = match selected_email() {
        EmailSelection::Default => default_email_id,
        EmailSelection::None => 0,
        EmailSelection::Selected(email_id)
            if account_emails
                .iter()
                .any(|email| email.id == email_id && email.is_verified) =>
        {
            email_id
        }
        EmailSelection::Selected(_) => 0,
    };
    let member_subscriptions: Vec<_> = subscriptions_table()
        .into_iter()
        .filter(|subscription| {
            subscription.subscriber_account_id == account_id
                && is_active_subscription(&subscription.status)
        })
        .collect();
    let active_topics: Vec<_> = topics_table()
        .into_iter()
        .filter(|topic| topic.active)
        .collect();

    rsx! {
        Container { fluid: true, class: "mt-4",
            Row { class: "mb-3 align-items-center",
                Col {
                    Button {
                        color: Color::Secondary,
                        size: Size::Sm,
                        class: "mb-2",
                        onclick: move |_| on_back.call(()),
                        Icon { name: "arrow-left", class: "me-2" }
                        {tid!("members-detail-back")}
                    }
                    h2 { class: "mb-0",
                        Icon { name: "person-badge-fill", class: "me-2" }
                        "{account.name}"
                        if account.is_active {
                            Badge { color: Color::Success, class: "ms-2 align-middle", {tid!("members-status-active")} }
                        } else {
                            Badge { color: Color::Danger, class: "ms-2 align-middle", {tid!("members-status-inactive")} }
                        }
                    }
                }
            }

            if let Some(Ok(())) = register_admin_result() {
                Alert {
                    color: Color::Success,
                    class: "mb-3",
                    {tid!("members-admin-add-success")}
                }
            }
            if let Some(Err(error_message)) = register_admin_result() {
                Alert {
                    color: Color::Danger,
                    class: "mb-3",
                    {tid!("members-admin-add-error", error: error_message)}
                }
            }

            Row { class: "mb-4",
                Col { xs: ColumnSize::Span(12),
                    Card {
                        class: "shadow-sm",
                        header_class: "bg-primary text-white",
                        header: rsx! {
                            h5 { class: "card-title mb-0",
                                Icon { name: "person-vcard-fill", class: "me-2" }
                                {tid!("members-detail-title")}
                            }
                        },
                        body: rsx! {
                            Row { class: "g-3 align-items-start",
                                Col { md: ColumnSize::Span(6),
                                    FormGroup { label: tid!("members-table-id"),
                                        code { "{account.id}" }
                                    }
                                    FormGroup { label: tid!("members-table-name"),
                                        p { class: "mb-0", "{account.name}" }
                                    }
                                }
                                Col { md: ColumnSize::Span(6),
                                    FormGroup { label: tid!("members-detail-identity"),
                                        code { class: "d-block text-break", "{identity_hex}" }
                                    }
                                    FormGroup { label: tid!("members-detail-admin-status"),
                                        if is_admin_identity {
                                            Badge { color: Color::Success,
                                                Icon { name: "shield-fill-check", class: "me-1" }
                                                {tid!("members-detail-admin")}
                                            }
                                        } else {
                                            Badge { color: Color::Secondary,
                                                {tid!("members-detail-not-admin")}
                                            }
                                        }
                                    }
                                    if !is_admin_identity {
                                        Button {
                                            color: Color::Primary,
                                            disabled: !account.is_active,
                                            onclick: move |_| show_admin_confirm.set(true),
                                            Icon { name: "person-plus-fill", class: "me-2" }
                                            {tid!("members-admin-add")}
                                        }
                                        if !account.is_active {
                                            FormText { {tid!("members-admin-inactive-help")} }
                                        }
                                    }
                                }
                            }
                        },
                    }
                }
            }

            Row { class: "g-3 mb-4",
                Col { lg: ColumnSize::Span(6),
                    Card {
                        class: "shadow-sm h-100",
                        header_class: "bg-primary text-white",
                        header: rsx! {
                            h5 { class: "card-title mb-0",
                                Icon { name: "envelope-fill", class: "me-2" }
                                {tid!("members-table-email")}
                            }
                        },
                        body: rsx! {
                            if account_emails.is_empty() {
                                p { class: "text-muted", {tid!("members-detail-emails-empty")} }
                            } else {
                                ListGroup { flush: true,
                                    for email in &account_emails {
                                        {
                                            let email_id = email.id;
                                            let is_primary = email.id == account.primary_email_id;
                                            let can_remove = email.source != EmailSource::ExternalSync && !is_primary;
                                            let primary_email = account_emails
                                                .iter()
                                                .find(|candidate| candidate.id == account.primary_email_id)
                                                .map(|primary| primary.email.clone());
                                            let removed_email = email.email.clone();
                                            let remove_email_for_row = remove_email.clone();
                                            rsx! {
                                                ListGroupItem { tag: "div", class: "d-flex justify-content-between align-items-center gap-2",
                                                    div { class: "text-break",
                                                        if is_primary {
                                                            strong { "{email.email}" }
                                                            Badge { color: Color::Info, class: "ms-2", {tid!("members-detail-primary-email")} }
                                                        } else {
                                                            "{email.email}"
                                                        }
                                                    }
                                                    if can_remove {
                                                        Button {
                                                            color: Color::Danger,
                                                            outline: true,
                                                            size: Size::Sm,
                                                            disabled: is_removing_email(),
                                                            "aria-label": tid!("members-remove-email"),
                                                            onclick: move |_| {
                                                                if is_removing_email() {
                                                                    return;
                                                                }
                                                                pending_email_removal.set(Some((removed_email.clone(), primary_email.clone())));
                                                                is_removing_email.set(true);
                                                                remove_email_for_row(email_id);
                                                            },
                                                            Icon { name: "trash" }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            if let Some(Ok(())) = remove_email_result() {
                                Alert { color: Color::Success, class: "mt-3 mb-0", {tid!("members-remove-email-success")} }
                            }
                            if let Some(Err(error_message)) = remove_email_result() {
                                Alert {
                                    color: Color::Danger,
                                    class: "mt-3 mb-0",
                                    {tid!("members-remove-email-error", error: error_message)}
                                }
                            }
                            if let Some(Ok(())) = add_email_result() {
                                Alert { color: Color::Success, class: "mt-3 mb-0", {tid!("members-add-email-success")} }
                            }
                            if let Some(Err(error_message)) = add_email_result() {
                                Alert {
                                    color: Color::Danger,
                                    class: "mt-3 mb-0",
                                    {tid!("members-add-email-error", error: error_message)}
                                }
                            }
                            div { class: "d-flex gap-2 mt-3",
                                Input {
                                    r#type: "email",
                                    placeholder: tid!("members-add-email-placeholder"),
                                    value: "{new_email}",
                                    disabled: is_adding_email(),
                                    oninput: move |event: FormEvent| new_email.set(event.value()),
                                }
                                Button {
                                    color: Color::Primary,
                                    disabled: new_email.read().trim().is_empty() || is_adding_email(),
                                    onclick: {
                                        let add_email = add_email.clone();
                                        move |_| {
                                            let email = new_email.read().trim().to_string();
                                            if !email.is_empty() {
                                                is_adding_email.set(true);
                                                add_email(account_id, email);
                                            }
                                        }
                                    },
                                    Icon { name: "plus-lg", class: "me-1" }
                                    {tid!("members-add-email")}
                                }
                            }
                        },
                    }
                }
                Col { lg: ColumnSize::Span(6),
                    Card {
                        class: "shadow-sm h-100",
                        header_class: "bg-primary text-white",
                        header: rsx! {
                            h5 { class: "card-title mb-0",
                                Icon { name: "tags-fill", class: "me-2" }
                                {tid!("members-table-subscriptions")}
                            }
                        },
                        body: rsx! {
                            if let Some(Ok(())) = add_subscription_result() {
                                Alert { color: Color::Success, class: "mb-3", {tid!("members-add-subscription-success")} }
                            }
                            if let Some(Err(error_message)) = add_subscription_result() {
                                Alert {
                                    color: Color::Danger,
                                    class: "mb-3",
                                    {tid!("members-add-subscription-error", error: error_message)}
                                }
                            }
                            if member_subscriptions.is_empty() {
                                p { class: "text-muted", {tid!("members-detail-subscriptions-empty")} }
                            } else {
                                ListGroup { flush: true,
                                    for subscription in &member_subscriptions {
                                        {
                                            let subscription_id = subscription.id;
                                            let topic_name = topics_table()
                                                .into_iter()
                                                .find(|topic| topic.id == subscription.topic_id)
                                                .map(|topic| topic.name)
                                                .unwrap_or_else(|| format!("#{}", subscription.topic_id));
                                            let email_name = account_emails
                                                .iter()
                                                .find(|email| email.id == subscription.account_email_id)
                                                .map(|email| email.email.clone())
                                                .unwrap_or_default();
                                            let status_color = status_color(&subscription.status);
                                            let remove_subscription_for_row = remove_subscription.clone();
                                            rsx! {
                                                ListGroupItem { tag: "div", class: "d-flex justify-content-between align-items-center gap-2",
                                                    div { class: "d-flex flex-wrap align-items-center gap-2",
                                                        Badge { color: status_color, "{topic_name}" }
                                                        span { class: "text-muted small", "{email_name}" }
                                                    }
                                                    Button {
                                                        color: Color::Danger,
                                                        outline: true,
                                                        size: Size::Sm,
                                                        "aria-label": tid!("members-remove-subscription"),
                                                        onclick: move |_| {
                                                            info!("Removing subscription {subscription_id}");
                                                            if let Err(error) = remove_subscription_for_row(subscription_id) {
                                                                error!("remove_subscription failed: {error:?}");
                                                            }
                                                        },
                                                        Icon { name: "trash" }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            Row { class: "g-2 mt-3 align-items-end",
                                Col { md: ColumnSize::Span(5),
                                    FormGroup { label: tid!("members-add-topic"),
                                        Select {
                                            value: "{selected_topic_id}",
                                            disabled: is_adding_subscription(),
                                            onchange: move |event: FormEvent| {
                                                if let Ok(id) = event.value().parse::<u64>() {
                                                    selected_topic_id.set(id);
                                                }
                                            },
                                            option { value: "0", {tid!("general-no-topic-selected")} }
                                            for topic in active_topics {
                                                option { value: "{topic.id}", "{topic.name}" }
                                            }
                                        }
                                    }
                                }
                                Col { md: ColumnSize::Span(5),
                                    FormGroup { label: tid!("subscriber-email-label"),
                                        Select {
                                            value: "{effective_email_id}",
                                            disabled: account_emails.is_empty() || is_adding_subscription(),
                                            onchange: move |event: FormEvent| {
                                                if let Ok(id) = event.value().parse::<u64>() {
                                                    selected_email.set(if id == 0 {
                                                        EmailSelection::None
                                                    } else {
                                                        EmailSelection::Selected(id)
                                                    });
                                                }
                                            },
                                            option { value: "0", {tid!("general-none")} }
                                            for email in &account_emails {
                                                option {
                                                    value: "{email.id}",
                                                    disabled: !email.is_verified,
                                                    if email.is_verified {
                                                        "{email.email}"
                                                    } else {
                                                        {tid!("members-email-unverified-option", email: email.email.clone())}
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                                Col { md: ColumnSize::Span(2),
                                    Button {
                                        color: Color::Primary,
                                        class: "w-100",
                                        disabled: selected_topic_id() == 0 || effective_email_id == 0 || is_adding_subscription(),
                                        onclick: {
                                            let add_subscription = add_subscription.clone();
                                            move |_| {
                                                let topic_id = selected_topic_id();
                                                if topic_id == 0 || effective_email_id == 0 {
                                                    return;
                                                }
                                                info!("Adding subscription: account={account_id}, email_id={effective_email_id}, topic={topic_id}");
                                                is_adding_subscription.set(true);
                                                add_subscription(
                                                    account_id,
                                                    effective_email_id,
                                                    topic_id,
                                                    SubscriptionStatus::ManuallySubscribed,
                                                );
                                            }
                                        },
                                        Icon { name: "plus-lg", class: "me-1" }
                                        {tid!("members-add-topic")}
                                    }
                                }
                            }
                        },
                    }
                }
            }
        }

        if !is_admin_identity {
            Modal {
                show: show_admin_confirm,
                title: tid!("members-admin-add-confirm-title"),
                body: rsx! {
                    p { {tid!("members-admin-add-confirm-body", name: account.name.clone())} }
                    code { class: "d-block small text-break", "{identity_hex}" }
                },
                footer: rsx! {
                    Button {
                        color: Color::Secondary,
                        onclick: move |_| show_admin_confirm.set(false),
                        {tid!("general-cancel")}
                    }
                    Button {
                        color: Color::Primary,
                        disabled: !account.is_active,
                        onclick: {
                            let register_admin = register_admin.clone();
                            let identity_hex = identity_hex.clone();
                            move |_| {
                                register_admin(identity_hex.clone());
                                show_admin_confirm.set(false);
                            }
                        },
                        Icon { name: "person-plus-fill", class: "me-2" }
                        {tid!("members-admin-add-confirm-button")}
                    }
                }
            }
        }
    }
}
