mod schema;
mod transports;

use awakelion_protocol::{RuntimeCommand, SchemaKind, StreamStateKind};
use leptos::prelude::*;
use web_sys::KeyboardEvent;

use crate::state::ViewerState;
use crate::transport::WsClient;
use schema::SchemaTabSection;
use transports::{ActiveStreamsSection, SocketFormSection, SocketFormSignals, ZenohConfigSection};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DrawerTab {
    Transports,
    Protobuf,
    FlatBuffers,
}

pub(super) fn trim_non_empty_str(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn schema_tab_label(state: ViewerState, kind: SchemaKind) -> String {
    let count = state.runtime.with(|rt| rt.schema(kind).message_types.len());
    let name = kind.display_name();
    if count > 0 {
        format!("{name} ({count})")
    } else {
        name.to_string()
    }
}

#[component]
pub fn ProtocolTriggerButton(state: ViewerState) -> impl IntoView {
    let runtime = state.runtime;

    let has_error = move || {
        runtime.with(|rt| {
            rt.last_error.is_some()
                || rt.protobuf.last_error.is_some()
                || rt.flatbuffers.last_error.is_some()
                || rt.streams.iter().any(|s| s.state == StreamStateKind::Error)
        })
    };

    view! {
        <button
            type="button"
            class="topbar-icon-btn settings-btn"
            class:active=move || state.protocol_panel_open.get()
            class:has-error=has_error
            aria-expanded=move || state.protocol_panel_open.get().to_string()
            title=move || state.locale.get().pick("Protocol settings", "协议设置")
            aria-label=move || state.locale.get().pick("Protocol settings", "协议设置")
            on:click=move |_| state.protocol_panel_open.update(|open| *open = !*open)
        >
            <span class="icon-swap-stage" aria-hidden="true">
                <svg
                    class="icon icon-gear"
                    viewBox="0 0 24 24"
                    fill="none"
                    stroke="currentColor"
                    stroke-width="2"
                    stroke-linecap="round"
                    stroke-linejoin="round"
                >
                    <path d="M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z" />
                    <circle cx="12" cy="12" r="3" />
                </svg>
            </span>
            <Show when=has_error>
                <span class="topbar-error-dot" aria-hidden="true"></span>
            </Show>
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
                        <strong class="drawer-title">
                            {move || state.locale.get().pick("Protocols", "协议设置")}
                        </strong>
                        <button
                            type="button"
                            class="drawer-close"
                            aria-label=move || state.locale.get().pick("Close", "关闭")
                            on:click=move |_| state.protocol_panel_open.set(false)
                        >
                            <svg
                                class="icon"
                                viewBox="0 0 24 24"
                                fill="none"
                                stroke="currentColor"
                                stroke-width="2"
                                stroke-linecap="round"
                                stroke-linejoin="round"
                                aria-hidden="true"
                            >
                                <path d="M18 6 6 18M6 6l12 12" />
                            </svg>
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
                            {move || schema_tab_label(state, SchemaKind::Protobuf)}
                        </button>
                        <button
                            type="button"
                            role="tab"
                            class:active=move || active_tab.get() == DrawerTab::FlatBuffers
                            on:click=move |_| active_tab.set(DrawerTab::FlatBuffers)
                        >
                            {move || schema_tab_label(state, SchemaKind::FlatBuffers)}
                        </button>
                    </nav>

                    <div class="drawer-body">
                        <Show when=move || active_tab.get() == DrawerTab::Transports>
                            <ActiveStreamsSection state=state ws=ws socket_form=socket_form />
                            <ZenohConfigSection state=state ws=ws />
                            <SocketFormSection state=state ws=ws form=socket_form />
                        </Show>

                        <Show when=move || active_tab.get() == DrawerTab::Protobuf>
                            <SchemaTabSection state=state ws=ws kind=SchemaKind::Protobuf />
                        </Show>

                        <Show when=move || active_tab.get() == DrawerTab::FlatBuffers>
                            <SchemaTabSection state=state ws=ws kind=SchemaKind::FlatBuffers />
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
                    {move || state.locale.get().pick("Host Prefix", "设备前缀")}
                </label>
                <span class="field-hint mono">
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
