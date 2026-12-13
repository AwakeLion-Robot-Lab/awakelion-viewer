use awakelion_protocol::{PayloadFormat, TopicFilter};
use leptos::prelude::*;

use crate::state::ViewerState;
use crate::views::client_selector::ClientSelector;

#[component]
pub fn TopicMonitor(state: ViewerState, active: Signal<bool>) -> impl IntoView {
    let topic_filter = RwSignal::new(String::new());

    let filtered_keys = Memo::new(move |_| {
        if !active.get() {
            return Vec::new();
        }
        let filter = TopicFilter {
            query: topic_filter.get(),
            client_id: state.selected_client.get(),
            hostname: state.selected_host.get(),
        };
        state.filtered_topic_keys(&filter)
    });

    let on_toggle_pause = move |_| {
        state.topics_paused.update(|paused| *paused = !*paused);
    };

    let on_clear = move |_| {
        state.clear_topics();
    };

    view! {
        <div class="viewer">
            <header class="header">
                <div class="identity">
                    <strong>{move || state.locale.get().pick("Topics", "话题")}</strong>
                    <span
                        class=move || format!("status-marker {}", state.connection_status.get().css_class())
                        aria-hidden="true"
                    ></span>
                    <span class="status-label">
                        {move || {
                            let count = filtered_keys.with(Vec::len);
                            match state.locale.get() {
                                crate::i18n::Locale::En if count == 1 => "1 topic".to_string(),
                                crate::i18n::Locale::En => format!("{count} topics"),
                                crate::i18n::Locale::Zh => format!("{count} 个话题"),
                            }
                        }}
                    </span>
                </div>

                <div class="toolbar">
                    <ClientSelector
                        state=state
                        title_en="Filter by node"
                        title_zh="按节点筛选"
                        aria_en="Filter topics by node"
                        aria_zh="按节点筛选话题"
                    />

                    <input
                        class="control filter-input"
                        type="search"
                        name="topic-filter"
                        autocomplete="off"
                        spellcheck="false"
                        placeholder=move || state.locale.get().pick("Search topics…", "搜索话题…")
                        aria-label=move || state.locale.get().pick("Search topics", "搜索话题")
                        prop:value=move || topic_filter.get()
                        on:input=move |ev| topic_filter.set(event_target_value(&ev))
                    />

                    <div class="actions">
                        <button
                            class="text-button"
                            class:active=move || state.topics_paused.get()
                            title=move || state.locale.get().pick("Pause updates", "暂停刷新")
                            aria-label=move || state.locale.get().pick("Pause updates", "暂停刷新")
                            aria-pressed=move || state.topics_paused.get().to_string()
                            on:click=on_toggle_pause
                        >
                            {move || {
                                let l = state.locale.get();
                                if state.topics_paused.get() {
                                    l.pick("Resume", "继续")
                                } else {
                                    l.pick("Pause", "暂停")
                                }
                            }}
                        </button>
                        <button
                            class="action-clear"
                            title=move || state.locale.get().pick("Clear topics", "清空话题")
                            aria-label=move || state.locale.get().pick("Clear topics", "清空话题")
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

            <main class="topic-list">
                <Show
                    when=move || !filtered_keys.with(Vec::is_empty)
                    fallback=move || {
                        let text = move || {
                            let l = state.locale.get();
                            if state.topics.with(|tracker| tracker.is_empty()) {
                                l.pick("No topics yet", "暂无话题数据").to_string()
                            } else {
                                l.pick("No matching topics", "没有匹配的话题").to_string()
                            }
                        };
                        view! { <div class="empty-state">{text}</div> }
                    }
                >
                    <For
                        each=move || filtered_keys.get()
                        key=|key| key.clone()
                        children=move |key| {
                            let snapshot = Memo::new(move |_| state.topic_snapshot(&key));
                            let field = move |extract: fn(&awakelion_protocol::TopicSnapshot) -> String| {
                                move || snapshot.with(|s| s.as_ref().map(extract).unwrap_or_default())
                            };
                            view! {
                                <article class="topic-card">
                                    <header class="topic-card-header">
                                        <div class="topic-title-group">
                                            <span
                                                class="client-badge"
                                                title=field(|v| v.client_id.clone())
                                            >
                                                {field(|v| v.hostname.clone())}
                                            </span>
                                            {move || {
                                                snapshot.with(|s| {
                                                    s.as_ref().and_then(|v| v.transport).map(|t| {
                                                        view! {
                                                            <span class=format!("host-transport {}", t.css_class())>
                                                                {t.short_label()}
                                                            </span>
                                                        }
                                                    })
                                                })
                                            }}
                                            {move || {
                                                snapshot.with(|s| {
                                                    s.as_ref().and_then(|v| {
                                                        let (label, format) = match (&v.schema, v.format) {
                                                            (Some(schema), fmt) => (
                                                                schema.clone(),
                                                                fmt.unwrap_or(PayloadFormat::Protobuf),
                                                            ),
                                                            (None, Some(fmt)) if fmt.is_schema() => {
                                                                (fmt.short_label().to_string(), fmt)
                                                            }
                                                            _ => return None,
                                                        };
                                                        let cls = format!("host-transport {}", format.css_class());
                                                        let is_fb = format == PayloadFormat::FlatBuffers;
                                                        Some(view! {
                                                            <span
                                                                class=cls
                                                                title=move || {
                                                                    let l = state.locale.get();
                                                                    if is_fb {
                                                                        l.pick("FlatBuffers table type", "FlatBuffers 表类型")
                                                                    } else {
                                                                        l.pick("Protobuf message type", "Protobuf 消息类型")
                                                                    }
                                                                }
                                                            >
                                                                {label}
                                                            </span>
                                                        })
                                                    })
                                                })
                                            }}
                                            <span class="topic-name">
                                                {field(|v| v.topic.clone())}
                                            </span>
                                        </div>
                                        <div class="topic-meta">
                                            <span class="topic-rate">
                                                {field(|v| format!("{:.1} Hz", v.rate_hz))}
                                            </span>
                                            <span class="topic-count">
                                                {field(|v| format!("#{}", v.sample_count))}
                                            </span>
                                            <span class="topic-time">
                                                {field(|v| v.timestamp_text.clone())}
                                            </span>
                                        </div>
                                    </header>
                                    <pre class="topic-payload">
                                        {field(|v| v.payload_pretty.clone())}
                                    </pre>
                                </article>
                            }
                        }
                    />
                </Show>
            </main>
        </div>
    }
}
