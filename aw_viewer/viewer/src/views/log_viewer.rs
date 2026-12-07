use awakelion_protocol::{ControlCommand, LOG_LEVELS, LogFilter, VirtualWindow, WireFrame};
use leptos::html;
use leptos::prelude::*;

use crate::state::{ConnectionStatus, ViewerState, format_timestamp_local};
use crate::transport::WsClient;
use crate::views::client_selector::ClientSelector;

const MIN_FONT_SIZE: i32 = 10;
const MAX_FONT_SIZE: i32 = 24;
const DEFAULT_FONT_SIZE: i32 = 14;
const FONT_STORAGE_KEY: &str = "logViewerFontSize";
const ROW_HEIGHT_PX: f64 = 26.0;
const OVERSCAN_ROWS: usize = 20;

fn load_persisted_font_size() -> i32 {
    web_sys::window()
        .and_then(|w| w.local_storage().ok().flatten())
        .and_then(|s| s.get_item(FONT_STORAGE_KEY).ok().flatten())
        .and_then(|raw| raw.parse::<i32>().ok())
        .map(|size| size.clamp(MIN_FONT_SIZE, MAX_FONT_SIZE))
        .unwrap_or(DEFAULT_FONT_SIZE)
}

fn persist_font_size(size: i32) {
    if let Some(storage) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) {
        let _ = storage.set_item(FONT_STORAGE_KEY, &size.to_string());
    }
}

#[component]
pub fn LogViewer(state: ViewerState, ws: StoredValue<WsClient, LocalStorage>) -> impl IntoView {
    let filter_text = RwSignal::new(String::new());
    let selected_level = RwSignal::new("DEBUG".to_string());
    let auto_scroll = RwSignal::new(true);
    let font_size = RwSignal::new(load_persisted_font_size());
    let scroll_top = RwSignal::new(0.0_f64);
    let viewport_height = RwSignal::new(640.0_f64);
    let container_ref = NodeRef::<html::Main>::new();

    let filtered_logs = Memo::new(move |_| {
        let filter = LogFilter {
            query: filter_text.get(),
            client_id: state.selected_client.get(),
            hostname: state.selected_host.get(),
        };
        state.filtered_logs(&filter)
    });

    let visible_window = Memo::new(move |_| {
        let total = filtered_logs.with(Vec::len);
        let window = VirtualWindow::compute(
            total,
            scroll_top.get(),
            viewport_height.get().max(200.0),
            ROW_HEIGHT_PX,
            OVERSCAN_ROWS,
        );
        let slice = filtered_logs.with(|all| all[window.start..window.end].to_vec());
        (window.top_padding_px, window.bottom_padding_px, slice)
    });

    let scroll_to_bottom = move || {
        if let Some(el) = container_ref.get() {
            let max_scroll = el.scroll_height();
            el.set_scroll_top(max_scroll);
            scroll_top.set(max_scroll as f64);
            let h = el.client_height() as f64;
            if h > 0.0 {
                viewport_height.set(h);
            }
        }
    };

    Effect::new(move |_| {
        let _len = filtered_logs.with(Vec::len);
        if auto_scroll.get() {
            request_animation_frame(move || {
                scroll_to_bottom();
            });
        }
    });

    let on_level_change = move |ev| {
        let next_level = event_target_value(&ev);
        selected_level.set(next_level.clone());
        let target = state
            .selected_client
            .get_untracked()
            .or_else(|| state.selected_host.get_untracked());
        if let Ok(cmd) = ControlCommand::set_level(next_level, target) {
            ws.with_value(|client| {
                client.send_frame(&WireFrame::Control(cmd));
            });
        }
    };

    let on_change_font = move |delta: i32| {
        let next = (font_size.get_untracked() + delta).clamp(MIN_FONT_SIZE, MAX_FONT_SIZE);
        font_size.set(next);
        persist_font_size(next);
    };

    let on_reconnect = move |_| {
        state.clear_logs();
        ws.with_value(WsClient::refresh);
    };

    let on_toggle_autoscroll = move |_| {
        let next = !auto_scroll.get_untracked();
        auto_scroll.set(next);
        if next {
            scroll_to_bottom();
        }
    };

    let on_clear = move |_| {
        state.clear_logs();
    };

    let on_scroll = move |_| {
        if let Some(el) = container_ref.get() {
            scroll_top.set(el.scroll_top() as f64);
            let h = el.client_height() as f64;
            if h > 0.0 {
                viewport_height.set(h);
            }
        }
    };

    view! {
        <div class="viewer">
            <header class="header">
                <div class="identity">
                    <strong>{move || state.locale.get().pick("Logs", "日志")}</strong>
                    <span
                        class=move || format!("status-marker {}", state.connection_status.get().css_class())
                        aria-hidden="true"
                    ></span>
                    <span class="status-label" aria-live="polite">
                        {move || state.connection_status.get().label(state.locale.get())}
                    </span>
                    <Show when=move || !state.clients.with(Vec::is_empty)>
                        <span class="client-count">
                            {move || {
                                let count = state.clients.with(Vec::len);
                                match state.locale.get() {
                                    crate::i18n::Locale::En if count == 1 => "1 node".to_string(),
                                    crate::i18n::Locale::En => format!("{count} nodes"),
                                    crate::i18n::Locale::Zh => format!("{count} 个节点"),
                                }
                            }}
                        </span>
                    </Show>
                </div>

                <div class="toolbar">
                    <ClientSelector
                        state=state
                        title_en="Filter by node"
                        title_zh="按节点筛选"
                        aria_en="Node filter"
                        aria_zh="节点筛选"
                    />

                    <select
                        class="control level-select"
                        title=move || state.locale.get().pick("Set log level", "设置日志级别")
                        aria-label=move || state.locale.get().pick("Log level", "日志级别")
                        prop:value=move || selected_level.get()
                        on:change=on_level_change
                    >
                        {LOG_LEVELS
                            .into_iter()
                            .map(|level| view! { <option value=level>{level}</option> })
                            .collect_view()}
                    </select>

                    <input
                        class="control filter-input"
                        type="search"
                        name="log-filter"
                        autocomplete="off"
                        spellcheck="false"
                        placeholder=move || state.locale.get().pick("Search logs…", "搜索日志…")
                        aria-label=move || state.locale.get().pick("Search logs", "搜索日志")
                        prop:value=move || filter_text.get()
                        on:input=move |ev| filter_text.set(event_target_value(&ev))
                    />

                    <div class="actions">
                        <button
                            class="text-button"
                            title=move || state.locale.get().pick("Decrease font size", "缩小字体")
                            aria-label=move || state.locale.get().pick("Decrease font size", "缩小字体")
                            on:click=move |_| on_change_font(-1)
                        >
                            "A-"
                        </button>
                        <button
                            class="text-button"
                            title=move || state.locale.get().pick("Increase font size", "放大字体")
                            aria-label=move || state.locale.get().pick("Increase font size", "放大字体")
                            on:click=move |_| on_change_font(1)
                        >
                            "A+"
                        </button>
                        <button
                            title=move || state.locale.get().pick("Reconnect", "重新连接")
                            aria-label=move || state.locale.get().pick("Reconnect", "重新连接")
                            on:click=on_reconnect
                        >
                            <svg class="icon" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="square" stroke-linejoin="miter" aria-hidden="true">
                                <path d="M13.5 8a5.5 5.5 0 1 1-1.4-3.7" />
                                <path d="M13.5 2.5v3h-3" />
                            </svg>
                        </button>
                        <button
                            class:active=move || auto_scroll.get()
                            title=move || state.locale.get().pick("Auto-scroll", "自动滚动")
                            aria-label=move || state.locale.get().pick("Auto-scroll", "自动滚动")
                            aria-pressed=move || auto_scroll.get().to_string()
                            on:click=on_toggle_autoscroll
                        >
                            <svg class="icon" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="square" stroke-linejoin="miter" aria-hidden="true">
                                <path d="M8 2.5v8.5" />
                                <path d="M4.5 7.5L8 11l3.5-3.5" />
                                <path d="M3.5 13.5h9" />
                            </svg>
                        </button>
                        <button
                            class="action-clear"
                            title=move || state.locale.get().pick("Clear logs", "清空日志")
                            aria-label=move || state.locale.get().pick("Clear logs", "清空日志")
                            on:click=on_clear
                        >
                            <svg class="icon" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="square" aria-hidden="true">
                                <path d="M4 4l8 8" />
                                <path d="M12 4l-8 8" />
                            </svg>
                        </button>
                    </div>
                </div>
            </header>

            <main
                node_ref=container_ref
                class="log-container"
                style=move || format!("font-size: {}px;", font_size.get())
                on:scroll=on_scroll
            >
                <Show
                    when=move || !filtered_logs.with(Vec::is_empty)
                    fallback=move || {
                        let text = move || {
                            let l = state.locale.get();
                            if state.logs.with(|buf| buf.is_empty()) {
                                let status = state.connection_status.get();
                                if status == ConnectionStatus::Connected {
                                    l.pick("No logs yet", "暂无日志").to_string()
                                } else {
                                    status.label(l).to_string()
                                }
                            } else {
                                l.pick("No matching logs", "没有匹配的日志").to_string()
                            }
                        };
                        view! { <div class="empty-state">{text}</div> }
                    }
                >
                    <div style=move || format!("height: {:.0}px;", visible_window.with(|w| w.0))></div>
                    <For
                        each=move || visible_window.with(|w| w.2.clone())
                        key=|entry| entry.id
                        children=move |entry| {
                            let record = entry.record;
                            let level_text = record.level_str().map(str::to_string);
                            let level_class = level_text
                                .as_deref()
                                .map(str::to_ascii_lowercase)
                                .unwrap_or_default();
                            let row_class = format!("log-entry {level_class}");
                            let timestamp_text = record
                                .timestamp
                                .as_ref()
                                .map(format_timestamp_local)
                                .filter(|s| !s.is_empty());
                            let location_text = record.format_location();
                            let source_badge = record.hostname.or(record.client_id);

                            view! {
                                <div class=row_class>
                                    {timestamp_text.map(|ts| {
                                        view! { <span class="timestamp">{format!("[{ts}]")}</span> }
                                    })}
                                    {source_badge.map(|badge| {
                                        view! {
                                            <Show when=move || state.selected_client.get().is_none()>
                                                <span class="client-badge">{badge.clone()}</span>
                                            </Show>
                                        }
                                    })}
                                    {level_text.map(|lvl| {
                                        view! { <span class="level">{format!("[{lvl}]")}</span> }
                                    })}
                                    {record.tid.map(|tid| {
                                        view! { <span class="tid">{format!("[TID: {tid}]")}</span> }
                                    })}
                                    {location_text.map(|loc| {
                                        view! { <span class="location">{format!("[{loc}]")}</span> }
                                    })}
                                    <span class="message">{record.msg}</span>
                                </div>
                            }
                        }
                    />
                    <div style=move || format!("height: {:.0}px;", visible_window.with(|w| w.1))></div>
                </Show>
            </main>
        </div>
    }
}
