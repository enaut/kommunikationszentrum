use ::dioxus::prelude::*;
use dioxus_bootstrap_css::prelude::*;
use dioxus_i18n::tid;

use crate::module_bindings::dioxus::{
    use_reducer_update_account_config, use_subscription, use_table_total_accounts,
    use_table_visible_account_configs, use_table_visible_account_emails,
    use_table_visible_accounts, use_table_visible_message_topics, use_table_visible_subscriptions,
};
use crate::pages::member_detail::MemberDetailPage;
use crate::pages::topic::status_color;
use crate::router::use_is_admin;

/// Admin-only member list. Member management actions live on each member's detail page.
#[component]
pub fn MembersPage() -> Element {
    use_subscription(&[
        "SELECT * FROM visible_accounts",
        "SELECT * FROM visible_account_emails",
        "SELECT * FROM visible_message_topics",
        "SELECT * FROM visible_subscriptions",
        "SELECT * FROM visible_account_configs",
        "SELECT * FROM total_accounts",
    ]);
    let is_admin = use_is_admin();
    let mut selected_account_id: Signal<Option<u64>> = use_signal(|| None);
    let accounts = use_table_visible_accounts();
    let account_emails = use_table_visible_account_emails();
    let subscriptions = use_table_visible_subscriptions();
    let topics = use_table_visible_message_topics();
    let configs = use_table_visible_account_configs();
    let total_accounts_table = use_table_total_accounts();
    let update_config = use_reducer_update_account_config();

    if !is_admin {
        return rsx! {
            Container { fluid: true, class: "mt-4",
                Alert { color: Color::Danger, {tid!("members-admin-only")} }
            }
        };
    }

    if let Some(account_id) = selected_account_id() {
        return rsx! {
            MemberDetailPage {
                account_id,
                on_back: move |_| selected_account_id.set(None),
            }
        };
    }

    let config = configs().into_iter().next();
    let search_query = config
        .as_ref()
        .and_then(|c| c.member_search_query.clone())
        .unwrap_or_default();
    let current_offset = config.as_ref().map(|c| c.member_offset).unwrap_or(0);
    let current_limit = config.as_ref().map(|c| c.member_limit).unwrap_or(50);

    let total_accounts = total_accounts_table()
        .into_iter()
        .next()
        .map(|r| r.count as u32)
        .unwrap_or_else(|| accounts().len() as u32);
    let search_matching_accounts = config
        .as_ref()
        .map(|c| c.search_matching_accounts)
        .unwrap_or(total_accounts);

    let all_accounts = accounts();

    // filtered_accounts is now just all_accounts because the server already filters and slices
    let mut filtered_accounts = all_accounts.clone();
    filtered_accounts.sort_by_key(|a| a.id);

    rsx! {
        Container { fluid: true, class: "mt-4",
            Row { class: "mb-3 align-items-center",
                Col { md: ColumnSize::Span(6),
                    h2 { class: "mb-0",
                        Icon { name: "people-fill", class: "me-2" }
                        {tid!("members-page-title")}
                    }
                    p { class: "text-muted mt-1 mb-0",
                        Badge { color: Color::Primary, class: "me-2", "{search_matching_accounts} / {total_accounts}" }
                        {tid!("members-summary")}
                    }
                }
                Col { md: ColumnSize::Span(6), class: "mt-2 mt-md-0",
                    div { class: "d-flex align-items-center gap-2",
                        InputGroup { class: "mb-0",
                            InputGroupText { Icon { name: "search" } }
                            Input {
                                r#type: "search",
                                placeholder: tid!("subscriber-search-placeholder"),
                                value: "{search_query}",
                                oninput: {
                                    let update_config = update_config.clone();
                                    move |e: FormEvent| {
                                        let val = e.value();
                                        if val.is_empty() {
                                            let _ = update_config(None, None, None, false, Some(0), None, None, true, None, false, None, None, None, false);
                                        } else {
                                            let _ = update_config(None, None, None, false, Some(0), None, Some(val), false, None, false, None, None, None, false);
                                        }
                                    }
                                },
                            }
                        }
                        div { class: "ms-auto d-flex align-items-center gap-2 text-nowrap",
                            Button {
                                color: Color::Secondary,
                                outline: true,
                                size: Size::Sm,
                                disabled: current_offset == 0,
                                onclick: {
                                    let update_config = update_config.clone();
                                    move |_| {
                                        if current_offset >= current_limit {
                                            let _ = update_config(None, None, None, false, Some(current_offset - current_limit), None, None, false, None, false, None, None, None, false);
                                        } else {
                                            let _ = update_config(None, None, None, false, Some(0), None, None, false, None, false, None, None, None, false);
                                        }
                                    }
                                },
                                Icon { name: "chevron-left" }
                            }
                            span { class: "text-muted small",
                                {tid!("pagination-page", page: (current_offset / current_limit) + 1)}
                            }
                            Button {
                                color: Color::Secondary,
                                outline: true,
                                size: Size::Sm,
                                disabled: current_offset + current_limit >= search_matching_accounts,
                                onclick: {
                                    let update_config = update_config.clone();
                                    move |_| {
                                        let _ = update_config(None, None, None, false, Some(current_offset + current_limit), None, None, false, None, false, None, None, None, false);
                                    }
                                },
                                Icon { name: "chevron-right" }
                            }
                        }
                    }
                }
            }

            if filtered_accounts.is_empty() {
                Alert { color: Color::Info,
                    Icon { name: "info-circle", class: "me-2" }
                    {tid!("members-empty")}
                }
            } else {
                Card {
                    class: "shadow-sm",
                    body_class: "p-0",
                    body: rsx! {
                        Table { hover: true, responsive: true, class: "mb-0",
                            thead { class: "table-light",
                                tr {
                                    th { {tid!("members-table-id")} }
                                    th { {tid!("members-table-name")} }
                                    th { {tid!("members-table-email")} }
                                    th { {tid!("members-table-status")} }
                                    th { {tid!("members-table-subscriptions")} }
                                    th { {tid!("members-table-action")} }
                                }
                            }
                            tbody {
                                for account in filtered_accounts {
                                    {
                                        let acct_id = account.id;
                                        let emails: Vec<_> = account_emails()
                                            .into_iter()
                                            .filter(|email| email.account_id == acct_id)
                                            .collect();
                                        let member_subs: Vec<_> = subscriptions()
                                            .into_iter()
                                            .filter(|subscription| {
                                                subscription.subscriber_account_id == acct_id
                                                    && crate::pages::is_active_subscription(&subscription.status)
                                            })
                                            .collect();
                                        rsx! {
                                            tr {
                                                td {
                                                    code { "{account.id}" }
                                                }
                                                td { "{account.name}" }
                                                td {
                                                    div { class: "d-flex flex-column gap-1",
                                                        for email in &emails {
                                                            small { class: "text-muted",
                                                                if email.id == account.primary_email_id {
                                                                    strong { "{email.email}" }
                                                                } else {
                                                                    "{email.email}"
                                                                }
                                                            }
                                                        }
                                                    }
                                                }
                                                td {
                                                    if account.is_active {
                                                        Badge { color: Color::Success, {tid!("members-status-active")} }
                                                    } else {
                                                        Badge { color: Color::Danger, {tid!("members-status-inactive")} }
                                                    }
                                                }
                                                td {
                                                    for subscription in &member_subs {
                                                        {
                                                            let topic_color = status_color(&subscription.status);
                                                            let topic_name = topics()
                                                                .into_iter()
                                                                .find(|topic| topic.id == subscription.topic_id)
                                                                .map(|topic| topic.name)
                                                                .unwrap_or_else(|| format!("#{}", subscription.topic_id));
                                                            let email = emails
                                                                .iter()
                                                                .find(|email| email.id == subscription.account_email_id)
                                                                .map(|email| email.email.clone())
                                                                .unwrap_or_default();
                                                            let display_name = format!("{} ({})", topic_name, email);
                                                            rsx! {
                                                                Badge {
                                                                    color: topic_color,
                                                                    class: "me-1 mb-1",
                                                                    "{display_name}"
                                                                }
                                                            }
                                                        }
                                                    }
                                                }
                                                td { class: "text-nowrap",
                                                    Button {
                                                        color: Color::Primary,
                                                        size: Size::Sm,
                                                        onclick: move |_| selected_account_id.set(Some(acct_id)),
                                                        Icon { name: "person-vcard", class: "me-1" }
                                                        {tid!("members-detail-open")}
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    },
                }
            }
        }
    }
}
