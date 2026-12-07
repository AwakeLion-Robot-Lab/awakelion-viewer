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
                        {move || state.locale.get().pick("Topics", "主题")}
                    </button>
                </nav>

                <div class="topbar-controls">
                    <button
                        type="button"
                        class="topbar-tool-btn"
                        title=move || state.locale.get().pick("Switch to Chinese", "切换为英文")
                        aria-label=move || state.locale.get().pick("Switch language", "切换语言")
                        on:click=move |_| state.toggle_locale()
                    >
                        {move || match state.locale.get() {
                            Locale::En => "中文",
                            Locale::Zh => "EN",
                        }}
                    </button>

                    <button
                        type="button"
                        class="topbar-tool-btn icon-only"
                        title=move || match state.theme.get() {
                            Theme::Dark => state.locale.get().pick("Light theme", "浅色模式"),
                            Theme::Light => state.locale.get().pick("Dark theme", "深色模式"),
                        }
                        aria-label=move || state.locale.get().pick("Toggle theme", "切换深浅模式")
                        on:click=move |_| state.toggle_theme()
                    >
                        {move || match state.theme.get() {
                            Theme::Dark => view! {
                                <svg class="icon" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" aria-hidden="true">
                                    <circle cx="8" cy="8" r="3" />
                                    <path d="M8 1.5v1.6M8 12.9v1.6M1.5 8h1.6M12.9 8h1.6M3.4 3.4l1.1 1.1M11.5 11.5l1.1 1.1M12.6 3.4l-1.1 1.1M4.5 11.5l-1.1 1.1" />
                                </svg>
                            }.into_any(),
                            Theme::Light => view! {
                                <svg class="icon" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                                    <path d="M13.2 9.6A5.5 5.5 0 0 1 6.4 2.8a5.5 5.5 0 1 0 6.8 6.8z" />
                                </svg>
                            }.into_any(),
                        }}
                    </button>

                    <ProtocolTriggerButton state=state />
                </div>
            </header>

            <HostnameBubbles state=state />

            <div class="content">
                <div class="view-panel" class:hidden=move || active_view.get() != ActiveView::Logs>
                    <LogViewer state=state ws=ws />
                </div>
                <div class="view-panel" class:hidden=move || active_view.get() != ActiveView::Topics>
                    <TopicMonitor state=state />
                </div>
            </div>

            <ProtocolDrawer state=state ws=ws />
        </div>
    }
}
