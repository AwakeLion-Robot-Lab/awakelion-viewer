mod protobuf;
mod transports;

use awakelion_protocol::{RuntimeCommand, StreamStateKind, TransportKind};
use leptos::prelude::*;
use web_sys::KeyboardEvent;

use crate::state::ViewerState;
use crate::transport::WsClient;
use protobuf::ProtobufTabSection;
use transports::{ActiveStreamsSection, SocketFormSection, SocketFormSignals, ZenohConfigSection};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DrawerTab {
    Transports,
    Protobuf,
}

pub(super) fn trim_non_empty_str(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

#[component]
pub fn ProtocolTriggerButton(state: ViewerState) -> impl IntoView {
    let runtime = state.runtime;

    let summary_pills = move || {
        runtime.with(|rt| {
            let mut pills: Vec<(&'static str, &'static str)> = Vec::new();
            let mut udp_count = 0usize;
            let mut tcp_count = 0usize;
            let mut zenoh_state = StreamStateKind::Stopped;
            for stream in &rt.streams {
                match stream.transport {
                    TransportKind::WebSocket => {}
                    TransportKind::Zenoh => zenoh_state = stream.state,
                    TransportKind::Udp if stream.state == StreamStateKind::Active => udp_count += 1,
                    TransportKind::Tcp if stream.state == StreamStateKind::Active => tcp_count += 1,
                    _ => {}
                }
            }
            pills.push(("WS", "ws"));
            if zenoh_state == StreamStateKind::Active || zenoh_state == StreamStateKind::Starting {
                pills.push(("ZENOH", "zenoh"));
            }
            if udp_count > 0 {
                pills.push(("UDP", "udp"));
            }
            if tcp_count > 0 {
                pills.push(("TCP", "tcp"));
            }
            if !rt.protobuf.message_types.is_empty() {
                pills.push(("PB", "pb"));
            }
            pills
        })
    };

    let has_error = move || {
        runtime.with(|rt| {
            rt.last_error.is_some()
                || rt.protobuf.last_error.is_some()
                || rt.streams.iter().any(|s| s.state == StreamStateKind::Error)
        })
    };

    let prefix_display = move || {
        runtime.with(|rt| {
            if rt.host_prefix.is_empty() {
                "*".to_string()
            } else {
                rt.host_prefix.clone()
            }
        })
    };

    view! {
        <button
            type="button"
            class="protocol-trigger"
            class:active=move || state.protocol_panel_open.get()
            class:has-error=has_error
            aria-expanded=move || state.protocol_panel_open.get().to_string()
            aria-label=move || state.locale.get().pick(
                "Protocol and decoder settings",
                "协议与解码设置",
            )
            on:click=move |_| state.protocol_panel_open.update(|open| *open = !*open)
        >
            <span
                class="protocol-trigger-prefix"
                title=move || state.locale.get().pick("Active host prefix", "当前主机前缀")
            >
                {move || format!("{}: {}", state.locale.get().pick("prefix", "前缀"), prefix_display())}
            </span>
            <span class="protocol-trigger-pills">
                {move || {
                    summary_pills()
                        .into_iter()
                        .map(|(label, cls)| {
                            view! { <span class=format!("proto-mini-pill {cls}")>{label}</span> }
                        })
                        .collect_view()
                }}
            </span>
            <span class="protocol-trigger-label">
                {move || state.locale.get().pick("Protocols", "协议")}
            </span>
        </button>
    }
}

#[component]
pub fn ProtocolDrawer(
    state: ViewerState,
    ws: StoredValue<WsClient, LocalStorage>,
) -> impl IntoView {
    let active_tab = RwSignal::new(DrawerTab::Transports);
    let socket_form = SocketFormSignals::new();

    let on_drawer_keydown = move |ev: KeyboardEvent| {
        if ev.key() == "Escape" {
            state.protocol_panel_open.set(false);
        }
    };

    view! {
        <Show when=move || state.protocol_panel_open.get()>
            <div
                class="drawer-backdrop"
                on:click=move |_| state.protocol_panel_open.set(false)
                on:keydown=on_drawer_keydown
            >
                <aside
                    class="protocol-drawer"
                    role="dialog"
                    aria-modal="true"
                    aria-label=move || state.locale.get().pick("Protocol settings", "协议设置")
                    on:click=move |ev| ev.stop_propagation()
                >
                    <header class="drawer-header">
                        <div class="drawer-title">
                            <strong>{move || state.locale.get().pick("Protocols", "协议设置")}</strong>
                            <span class="drawer-subtitle">"Zenoh · Socket · Protobuf"</span>
                        </div>
                        <button
                            type="button"
                            class="drawer-close"
                            aria-label=move || state.locale.get().pick("Close", "关闭")
                            on:click=move |_| state.protocol_panel_open.set(false)
                        >
                            "×"
                        </button>
                    </header>

                    <HostPrefixSection state=state ws=ws />

                    {move || {
                        state.runtime.get().last_error.map(|err| {
                            view! {
                                <section class="drawer-section">
                                    <div class="drawer-error">{err}</div>
                                </section>
                            }
                        })
                    }}

                    <nav class="drawer-tabs" role="tablist">
                        <button
                            type="button"
                            role="tab"
                            class:active=move || active_tab.get() == DrawerTab::Transports
                            on:click=move |_| active_tab.set(DrawerTab::Transports)
                        >
                            {move || state.locale.get().pick("Streams", "数据流")}
                        </button>
                        <button
                            type="button"
                            role="tab"
                            class:active=move || active_tab.get() == DrawerTab::Protobuf
                            on:click=move |_| active_tab.set(DrawerTab::Protobuf)
                        >
                            {move || {
                                let count = state.runtime.with(|r| r.protobuf.message_types.len());
                                if count > 0 {
                                    format!("Protobuf ({count})")
                                } else {
                                    "Protobuf".to_string()
                                }
                            }}
                        </button>
                    </nav>

                    <div class="drawer-body">
                        <Show when=move || active_tab.get() == DrawerTab::Transports>
                            <ActiveStreamsSection state=state ws=ws socket_form=socket_form />
                            <ZenohConfigSection state=state ws=ws />
                            <SocketFormSection state=state ws=ws form=socket_form />
                        </Show>

                        <Show when=move || active_tab.get() == DrawerTab::Protobuf>
                            <ProtobufTabSection state=state ws=ws />
                        </Show>
                    </div>
                </aside>
            </div>
        </Show>
    }
}

#[component]
fn HostPrefixSection(state: ViewerState, ws: StoredValue<WsClient, LocalStorage>) -> impl IntoView {
    let host_prefix_input = RwSignal::new(state.runtime.get_untracked().host_prefix);
    let last_prefix = StoredValue::new_local(Option::<String>::None);

    Effect::new(move |_| {
        let current = state.runtime.with(|rt| rt.host_prefix.clone());
        last_prefix.update_value(|prev| {
            if prev.as_deref() != Some(current.as_str()) {
                host_prefix_input.set(current.clone());
                *prev = Some(current);
            }
        });
    });

    let apply_host_prefix = move || {
        let prefix = host_prefix_input.get_untracked();
        ws.with_value(|client| {
            client.send_runtime_command(RuntimeCommand::SetHostPrefix {
                host_prefix: prefix,
            });
        });
    };

    view! {
        <section class="drawer-section prefix-section">
            <div class="section-row">
                <label class="field-label" for="viewer-host-prefix">
                    {move || state.locale.get().pick("Host Prefix", "主机前缀")}
                </label>
                <span class="field-hint">
                    {move || {
                        let p = host_prefix_input.get();
                        let trimmed = p.trim().trim_matches('/');
                        if trimmed.is_empty() {
                            "<hostname>/<topic>".to_string()
                        } else {
                            format!("{trimmed}/<hostname>/<topic>")
                        }
                    }}
                </span>
            </div>
            <div class="inline-form">
                <input
                    id="viewer-host-prefix"
                    class="control drawer-input mono"
                    type="text"
                    placeholder=move || state.locale.get().pick("awakelion (empty = all)", "awakelion（留空匹配全部）")
                    prop:value=move || host_prefix_input.get()
                    on:input=move |ev| host_prefix_input.set(event_target_value(&ev))
                    on:keydown=move |ev: KeyboardEvent| {
                        if ev.key() == "Enter" {
                            apply_host_prefix();
                        }
                    }
                />
                <button
                    type="button"
                    class="drawer-btn primary"
                    on:click=move |_| apply_host_prefix()
                >
                    {move || state.locale.get().pick("Apply", "应用")}
                </button>
            </div>
        </section>
    }
}
