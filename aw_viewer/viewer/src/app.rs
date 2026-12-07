use leptos::prelude::*;

use crate::i18n::{Locale, Theme};
use crate::state::ViewerState;
use crate::transport::WsClient;
use crate::views::client_selector::HostnameBubbles;
use crate::views::log_viewer::LogViewer;
use crate::views::protocol_panel::{ProtocolDrawer, ProtocolTriggerButton};
use crate::views::topic_monitor::TopicMonitor;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveView {
    Logs,
    Topics,
}

#[component]
pub fn App() -> impl IntoView {
    let active_view = RwSignal::new(ActiveView::Logs);
    let state = ViewerState::new();
    let ws = StoredValue::new_local(WsClient::new(state));

    ws.with_value(WsClient::start);
    on_cleanup(move || {
        ws.with_value(WsClient::stop);
    });

    view! {
        <div class="app-shell">
            <header class="topbar">
                <div class="brand">
                    <img src="/awakelion_logo.svg" alt="Awakelion Viewer logo" width="30" height="30" />
                    <span>"Awakelion Viewer"</span>
                </div>

                <nav
                    class="tabs"
                    role="tablist"
                    aria-label=move || state.locale.get().pick("Views", "视图切换")
                >
                    <button
                        role="tab"
                        aria-selected=move || (active_view.get() == ActiveView::Logs).to_string()
                        class:active=move || active_view.get() == ActiveView::Logs
                        on:click=move |_| active_view.set(ActiveView::Logs)
                    >
                        {move || state.locale.get().pick("Logs", "日志")}
                    </button>
                    <button
                        role="tab"
                        aria-selected=move || (active_view.get() == ActiveView::Topics).to_string()
                        class:active=move || active_view.get() == ActiveView::Topics
                        on:click=move |_| active_view.set(ActiveView::Topics)
                    >
                        {move || state.locale.get().pick("Topics", "话题")}
                    </button>
                </nav>

                <div class="topbar-controls">
                    <button
                        type="button"
                        class="topbar-icon-btn locale-btn"
                        class:is-zh=move || state.locale.get() == Locale::Zh
                        title=move || state.locale.get().pick("Switch to Chinese", "切换为英文")
                        aria-label=move || state.locale.get().pick("Switch language", "切换语言")
                        on:click=move |_| state.toggle_locale()
                    >
                        <span class="icon-swap-stage" aria-hidden="true">
                            <span class="locale-glyph glyph-zh">"中"</span>
                            <span class="locale-glyph glyph-en">"EN"</span>
                        </span>
                    </button>

                    <button
                        type="button"
                        class="topbar-icon-btn theme-btn"
                        class:is-light=move || state.theme.get() == Theme::Light
                        title=move || match state.theme.get() {
                            Theme::Dark => state.locale.get().pick("Light theme", "浅色模式"),
                            Theme::Light => state.locale.get().pick("Dark theme", "深色模式"),
                        }
                        aria-label=move || state.locale.get().pick("Toggle theme", "切换深浅模式")
                        on:click=move |_| state.toggle_theme()
                    >
                        <span class="icon-swap-stage" aria-hidden="true">
                            <svg
                                class="icon theme-icon icon-sun"
                                viewBox="0 0 24 24"
                                fill="none"
                                stroke="currentColor"
                                stroke-width="2"
                                stroke-linecap="round"
                                stroke-linejoin="round"
                            >
                                <circle cx="12" cy="12" r="4" />
                                <path d="M12 2v2M12 20v2M4.93 4.93l1.41 1.41M17.66 17.66l1.41 1.41M2 12h2M20 12h2M6.34 17.66l-1.41 1.41M19.07 4.93l-1.41 1.41" />
                            </svg>
                            <svg
                                class="icon theme-icon icon-moon"
                                viewBox="0 0 24 24"
                                fill="none"
                                stroke="currentColor"
                                stroke-width="2"
                                stroke-linecap="round"
                                stroke-linejoin="round"
                            >
                                <path d="M21 12.79A9 9 0 1 1 11.21 3 7 7 0 0 0 21 12.79z" />
                            </svg>
                        </span>
                    </button>

                    <ProtocolTriggerButton state=state />
                </div>
            </header>

            <HostnameBubbles state=state />

            <div class="content">
                <div class="view-panel" class:hidden=move || active_view.get() != ActiveView::Logs>
                    <LogViewer
                        state=state
                        ws=ws
                        active=Signal::derive(move || active_view.get() == ActiveView::Logs)
                    />
                </div>
                <div class="view-panel" class:hidden=move || active_view.get() != ActiveView::Topics>
                    <TopicMonitor
                        state=state
                        active=Signal::derive(move || active_view.get() == ActiveView::Topics)
                    />
                </div>
            </div>

            <ProtocolDrawer state=state ws=ws />
        </div>
    }
}
