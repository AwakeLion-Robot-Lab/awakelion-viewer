use awakelion_protocol::PayloadFormat;
use leptos::prelude::*;

use crate::state::ViewerState;

#[component]
pub fn ClientSelector(
    state: ViewerState,
    title_en: &'static str,
    title_zh: &'static str,
    aria_en: &'static str,
    aria_zh: &'static str,
) -> impl IntoView {
    let on_client_change = move |ev| {
        let value = event_target_value(&ev);
        if value.is_empty() {
            state.selected_client.set(None);
        } else {
            state.selected_client.set(Some(value));
            state.selected_host.set(None);
        }
    };

    view! {
        <select
            class="control client-select"
            title=move || state.locale.get().pick(title_en, title_zh)
            aria-label=move || state.locale.get().pick(aria_en, aria_zh)
            prop:value=move || state.selected_client.get().unwrap_or_default()
            on:change=on_client_change
        >
            <option value="">{move || state.locale.get().pick("All Nodes", "全部节点")}</option>
            <For
                each=move || state.clients.get()
                key=|client| {
                    (
                        client.client_id.clone(),
                        client.display_host().to_string(),
                        client.name.clone(),
                        client.transport,
                        client.formats.clone(),
                    )
                }
                children=move |client| {
                    let value = client.client_id.clone();
                    let host = client.display_host().to_string();
                    let transport = client.transport.short_label();
                    let pb_suffix = if client.formats.contains(&PayloadFormat::Protobuf) {
                        "/PB"
                    } else {
                        ""
                    };
                    let label = if host == client.name {
                        format!("[{transport}{pb_suffix}] {host}")
                    } else {
                        format!("[{transport}{pb_suffix}] {host} / {}", client.name)
                    };
                    view! { <option value=value>{label}</option> }
                }
            />
        </select>
    }
}

#[component]
pub fn HostnameBubbles(state: ViewerState) -> impl IntoView {
    let devices = Memo::new(move |_| state.host_devices());
    let is_all_active =
        move || state.selected_host.get().is_none() && state.selected_client.get().is_none();

    view! {
        <div
            class="device-bubbles"
            role="group"
            aria-label=move || state.locale.get().pick("Connected devices", "在线设备")
        >
            <button
                type="button"
                class="host-bubble"
                class:active=is_all_active
                aria-pressed=move || is_all_active().to_string()
                on:click=move |_| {
                    state.selected_host.set(None);
                    state.selected_client.set(None);
                }
            >
                <span class="host-dot all" aria-hidden="true"></span>
                <span class="host-name">{move || state.locale.get().pick("All Devices", "全部设备")}</span>
                <span class="host-metric">
                    {move || devices.with(Vec::len)}
                </span>
            </button>

            <For
                each=move || {
                    devices.with(|list| {
                        list.iter()
                            .map(|d| d.hostname.clone())
                            .collect::<Vec<String>>()
                    })
                }
                key=|hostname| hostname.clone()
                children=move |hostname| {
                    let host_key = hostname.clone();
                    let host_for_active = hostname.clone();
                    let host_for_pressed = hostname.clone();
                    let host_for_click = hostname.clone();
                    let host_for_label = hostname;

                    let summary = Memo::new(move |_| {
                        devices.with(|list| list.iter().find(|d| d.hostname == host_key).cloned())
                    });

                    let dot_class = move || {
                        summary.with(|item| match item {
                            Some(dev) => format!("host-dot {}", dev.primary_transport_class()),
                            None => "host-dot ws".to_string(),
                        })
                    };

                    let badges = move || {
                        summary.with(|item| {
                            item.as_ref()
                                .map(|dev| dev.protocol_badges())
                                .unwrap_or_else(|| vec![("WS", "ws")])
                        })
                    };

                    let metric_text = move || {
                        summary.with(|item| {
                            item.as_ref()
                                .map(|dev| dev.metric_badge())
                                .unwrap_or_default()
                        })
                    };

                    view! {
                        <button
                            type="button"
                            class="host-bubble"
                            class:active=move || state.selected_host.get().as_deref() == Some(host_for_active.as_str())
                            aria-pressed=move || {
                                (state.selected_host.get().as_deref() == Some(host_for_pressed.as_str()))
                                    .to_string()
                            }
                            on:click=move |_| {
                                state.selected_client.set(None);
                                if state.selected_host.get_untracked().as_deref()
                                    == Some(host_for_click.as_str())
                                {
                                    state.selected_host.set(None);
                                } else {
                                    state.selected_host.set(Some(host_for_click.clone()));
                                }
                            }
                        >
                            <span class=dot_class aria-hidden="true"></span>
                            <span class="host-name">{host_for_label}</span>
                            <span class="host-badges">
                                {move || {
                                    badges()
                                        .into_iter()
                                        .map(|(label, cls)| {
                                            view! {
                                                <span class=format!("host-transport {cls}")>{label}</span>
                                            }
                                        })
                                        .collect_view()
                                }}
                            </span>
                            <span class="host-metric">{metric_text}</span>
                        </button>
                    }
                }
            />
        </div>
    }
}
