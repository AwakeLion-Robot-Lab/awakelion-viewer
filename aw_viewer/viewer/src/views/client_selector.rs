use awakelion_protocol::PayloadFormat;
use leptos::prelude::*;

use crate::i18n::Locale;
use crate::state::{DeviceTransition, TrackedHostDevice, ViewerState};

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
    let online_devices = Memo::new(move |_| state.online_host_devices());
    let offline_devices = Memo::new(move |_| state.offline_host_devices());
    let total_devices = Memo::new(move |_| state.total_host_device_count());
    let is_all_active =
        move || state.selected_host.get().is_none() && state.selected_client.get().is_none();

    view! {
        <div
            class="device-bubbles"
            role="group"
            aria-label=move || state.locale.get().pick("Devices", "设备列表")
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
                    {move || total_devices.get()}
                </span>
            </button>

            <span class="device-group-divider" aria-hidden="true"></span>

            <div class="device-group online">
                <span class="device-group-label online">
                    <span class="status-lamp online" aria-hidden="true"></span>
                    <span>{move || state.locale.get().pick("Online", "在线")}</span>
                    <span class="device-group-count">{move || online_devices.with(Vec::len)}</span>
                </span>
                <For
                    each=move || {
                        online_devices.with(|list| {
                            list.iter()
                                .map(|d| d.summary.hostname.clone())
                                .collect::<Vec<String>>()
                        })
                    }
                    key=|hostname| hostname.clone()
                    children=move |hostname| {
                        view! {
                            <HostDeviceBubble
                                state=state
                                hostname=hostname
                                devices=online_devices
                                online=true
                            />
                        }
                    }
                />
            </div>

            <span class="device-group-divider" aria-hidden="true"></span>

            <div class="device-group offline">
                <span class="device-group-label offline">
                    <span class="status-lamp offline" aria-hidden="true"></span>
                    <span>{move || state.locale.get().pick("Offline", "离线")}</span>
                    <span class="device-group-count">{move || offline_devices.with(Vec::len)}</span>
                </span>
                <For
                    each=move || {
                        offline_devices.with(|list| {
                            list.iter()
                                .map(|d| d.summary.hostname.clone())
                                .collect::<Vec<String>>()
                        })
                    }
                    key=|hostname| hostname.clone()
                    children=move |hostname| {
                        view! {
                            <HostDeviceBubble
                                state=state
                                hostname=hostname
                                devices=offline_devices
                                online=false
                            />
                        }
                    }
                />
            </div>
        </div>
    }
}

#[component]
fn HostDeviceBubble(
    state: ViewerState,
    hostname: String,
    devices: Memo<Vec<TrackedHostDevice>>,
    online: bool,
) -> impl IntoView {
    let host_key = hostname.clone();
    let host_for_active = hostname.clone();
    let host_for_pressed = hostname.clone();
    let host_for_click = hostname.clone();
    let host_for_label = hostname;

    let tracked = Memo::new(move |_| {
        devices.with(|list| {
            list.iter()
                .find(|d| d.summary.hostname == host_key)
                .cloned()
        })
    });

    let bubble_class = move || {
        let mut classes = String::from("host-bubble");
        if !online {
            classes.push_str(" is-offline");
        }
        if state.selected_host.get().as_deref() == Some(host_for_active.as_str()) {
            classes.push_str(" active");
        }
        tracked.with(|item| {
            if let Some(dev) = item {
                match dev.transition {
                    Some(DeviceTransition::CameOnline) if online => {
                        classes.push_str(" slide-to-online");
                    }
                    Some(DeviceTransition::WentOffline) if !online => {
                        classes.push_str(" slide-to-offline");
                    }
                    _ => {}
                }
            }
        });
        classes
    };

    let dot_class = move || {
        if !online {
            return "host-dot offline".to_string();
        }
        tracked.with(|item| match item {
            Some(dev) => format!("host-dot {}", dev.summary.primary_transport_class()),
            None => "host-dot ws".to_string(),
        })
    };

    let badges = move || {
        tracked.with(|item| {
            item.as_ref()
                .map(|dev| dev.summary.protocol_badges())
                .unwrap_or_else(|| vec![("WS", "ws")])
        })
    };

    let metric_text = move || {
        tracked.with(|item| {
            item.as_ref()
                .map(|dev| dev.summary.metric_badge())
                .unwrap_or_default()
        })
    };

    let metric_title = move || {
        let locale = state.locale.get();
        tracked.with(|item| {
            let Some(dev) = item else {
                return String::new();
            };
            if dev.summary.topic_count > 0 {
                let count = dev.summary.topic_count;
                match locale {
                    Locale::En if count == 1 => "1 topic".to_string(),
                    Locale::En => format!("{count} topics"),
                    Locale::Zh => format!("{count} 个话题"),
                }
            } else {
                let count = dev.summary.client_count;
                match locale {
                    Locale::En if count == 1 => "1 connected node".to_string(),
                    Locale::En => format!("{count} connected nodes"),
                    Locale::Zh => format!("{count} 个节点连接"),
                }
            }
        })
    };

    view! {
        <button
            type="button"
            class=bubble_class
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
            <span class="host-metric" title=metric_title>{metric_text}</span>
        </button>
    }
}
