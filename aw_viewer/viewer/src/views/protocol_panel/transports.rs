use awakelion_protocol::{
    PayloadEncoding, RuntimeCommand, SocketFraming, SocketKind, SocketStreamConfig,
    StreamStateKind, StreamStatus, TransportKind, ZenohStreamConfig, default_zenoh_key_for_prefix,
};
use leptos::prelude::*;

use super::trim_non_empty_str;
use crate::i18n::Locale;
use crate::state::ViewerState;
use crate::transport::WsClient;

fn stream_state_label(state: StreamStateKind, locale: Locale) -> &'static str {
    match state {
        StreamStateKind::Starting => locale.pick("Starting", "启动中"),
        StreamStateKind::Active => locale.pick("Running", "运行中"),
        StreamStateKind::Stopped => locale.pick("Stopped", "已停止"),
        StreamStateKind::Error => locale.pick("Error", "出错"),
    }
}

#[derive(Clone, Copy)]
pub(super) struct SocketFormSignals {
    pub editing_id: RwSignal<Option<String>>,
    kind: RwSignal<SocketKind>,
    bind: RwSignal<String>,
    encoding: RwSignal<PayloadEncoding>,
    framing: RwSignal<SocketFraming>,
    default_topic: RwSignal<String>,
    host_prefix: RwSignal<String>,
    feedback: RwSignal<Option<String>>,
}

impl SocketFormSignals {
    pub fn new() -> Self {
        Self {
            editing_id: RwSignal::new(None),
            kind: RwSignal::new(SocketKind::Udp),
            bind: RwSignal::new("0.0.0.0:9870".to_string()),
            encoding: RwSignal::new(PayloadEncoding::Auto),
            framing: RwSignal::new(SocketFraming::Auto),
            default_topic: RwSignal::new(String::new()),
            host_prefix: RwSignal::new(String::new()),
            feedback: RwSignal::new(None),
        }
    }

    pub fn load_stream(self, stream: &StreamStatus) {
        self.editing_id.set(Some(stream.id.clone()));
        self.kind.set(match stream.transport {
            TransportKind::Tcp => SocketKind::Tcp,
            _ => SocketKind::Udp,
        });
        self.bind.set(stream.endpoint.clone());
        self.encoding.set(stream.encoding);
        self.framing.set(stream.framing.unwrap_or_default());
        self.default_topic
            .set(stream.default_topic.clone().unwrap_or_default());
        self.host_prefix
            .set(stream.host_prefix.clone().unwrap_or_default());
        self.feedback.set(None);
    }

    pub fn reset_editing(self) {
        self.editing_id.set(None);
        self.feedback.set(None);
    }
}

fn format_bytes(bytes: u64) -> String {
    if bytes >= 1_048_576 {
        format!("{:.1} MiB", bytes as f64 / 1_048_576.0)
    } else if bytes >= 1024 {
        format!("{:.1} KiB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

#[component]
pub(super) fn ActiveStreamsSection(
    state: ViewerState,
    ws: StoredValue<WsClient, LocalStorage>,
    socket_form: SocketFormSignals,
) -> impl IntoView {
    view! {
        <section class="drawer-section">
            <div class="section-title">{move || state.locale.get().pick("Streams", "当前数据流")}</div>
            <div class="stream-list">
                <For
                    each=move || state.runtime.get().streams
                    key=|s| {
                        (
                            s.id.clone(),
                            s.state,
                            s.endpoint.clone(),
                            s.rx_packets,
                            s.rx_bytes,
                            s.error.clone(),
                        )
                    }
                    children=move |stream| {
                        let is_ws = stream.id == "ws-builtin";
                        let is_zenoh = stream.id == "zenoh";
                        let is_socket = !is_ws && !is_zenoh;
                        let is_running = matches!(
                            stream.state,
                            StreamStateKind::Active | StreamStateKind::Starting
                        );
                        let toggle_id = stream.id.clone();
                        let remove_id = stream.id.clone();
                        let edit_snapshot = stream.clone();
                        let transport_cls = stream.transport.css_class();
                        let transport_label = stream.transport.short_label();
                        let state_cls = stream.state.css_class();
                        let stream_state = stream.state;
                        let rx_packets = stream.rx_packets;
                        let rx_bytes = stream.rx_bytes;

                        view! {
                            <div class="stream-row">
                                <div class="stream-row-main">
                                    <span class=format!("stream-dot {state_cls}")></span>
                                    <span class=format!("host-transport {transport_cls}")>
                                        {transport_label}
                                    </span>
                                    <span class="stream-endpoint">{stream.endpoint}</span>
                                    <span class="stream-state">
                                        {move || stream_state_label(stream_state, state.locale.get())}
                                    </span>
                                    <span class="stream-stats">
                                        {move || {
                                            let l = state.locale.get();
                                            if is_ws {
                                                let live_ws = state.clients.with(|list| {
                                                    list.iter()
                                                        .filter(|c| c.transport == TransportKind::WebSocket)
                                                        .count()
                                                });
                                                match l {
                                                    Locale::En if live_ws == 1 => "1 client".to_string(),
                                                    Locale::En => format!("{live_ws} clients"),
                                                    Locale::Zh => format!("{live_ws} 个连接"),
                                                }
                                            } else {
                                                match l {
                                                    Locale::En => format!(
                                                        "{rx_packets} pkts · {}",
                                                        format_bytes(rx_bytes)
                                                    ),
                                                    Locale::Zh => format!(
                                                        "{rx_packets} 包 · {}",
                                                        format_bytes(rx_bytes)
                                                    ),
                                                }
                                            }
                                        }}
                                    </span>
                                    <span class="stream-actions">
                                        {(!is_ws).then(|| {
                                            let next_enabled = !is_running;
                                            let btn_cls = if is_running {
                                                "drawer-btn compact"
                                            } else {
                                                "drawer-btn primary compact"
                                            };
                                            view! {
                                                <button
                                                    type="button"
                                                    class=btn_cls
                                                    on:click=move |_| {
                                                        let id = toggle_id.clone();
                                                        ws.with_value(|client| {
                                                            client.send_runtime_command(
                                                                RuntimeCommand::SetStreamEnabled {
                                                                    id,
                                                                    enabled: next_enabled,
                                                                },
                                                            );
                                                        });
                                                    }
                                                >
                                                    {move || {
                                                        let l = state.locale.get();
                                                        if is_running {
                                                            l.pick("Stop", "停止")
                                                        } else {
                                                            l.pick("Start", "启动")
                                                        }
                                                    }}
                                                </button>
                                            }
                                        })}
                                        {is_socket.then(|| {
                                            let snap = edit_snapshot.clone();
                                            view! {
                                                <button
                                                    type="button"
                                                    class="drawer-btn compact"
                                                    on:click=move |_| socket_form.load_stream(&snap)
                                                >
                                                    {move || state.locale.get().pick("Edit", "编辑")}
                                                </button>
                                            }
                                        })}
                                        {is_socket.then(|| {
                                            view! {
                                                <button
                                                    type="button"
                                                    class="drawer-btn danger compact"
                                                    title=move || state.locale.get().pick("Remove stream", "删除数据流")
                                                    aria-label=move || state.locale.get().pick("Remove stream", "删除数据流")
                                                    on:click=move |_| {
                                                        let id = remove_id.clone();
                                                        if socket_form.editing_id.get_untracked().as_deref()
                                                            == Some(id.as_str())
                                                        {
                                                            socket_form.reset_editing();
                                                        }
                                                        ws.with_value(|client| {
                                                            client.send_runtime_command(
                                                                RuntimeCommand::RemoveStream { id },
                                                            );
                                                        });
                                                    }
                                                >
                                                    "×"
                                                </button>
                                            }
                                        })}
                                    </span>
                                </div>
                                {stream.error.map(|err| {
                                    view! { <div class="drawer-error">{err}</div> }
                                })}
                            </div>
                        }
                    }
                />
            </div>
        </section>
    }
}

#[component]
pub(super) fn ZenohConfigSection(
    state: ViewerState,
    ws: StoredValue<WsClient, LocalStorage>,
) -> impl IntoView {
    let initial = state.runtime.get_untracked().zenoh;
    let zenoh_enabled = RwSignal::new(initial.enabled);
    let zenoh_connect = RwSignal::new(initial.connect_endpoints.join(", "));
    let zenoh_key = RwSignal::new(initial.key_expr.unwrap_or_default());
    let zenoh_multicast = RwSignal::new(initial.enable_multicast_scouting);
    let last_synced = StoredValue::new_local(Option::<ZenohStreamConfig>::None);

    Effect::new(move |_| {
        let z = state.runtime.with(|rt| rt.zenoh.clone());
        last_synced.update_value(|prev| {
            if prev.as_ref() != Some(&z) {
                zenoh_enabled.set(z.enabled);
                zenoh_connect.set(z.connect_endpoints.join(", "));
                zenoh_key.set(z.key_expr.clone().unwrap_or_default());
                zenoh_multicast.set(z.enable_multicast_scouting);
                *prev = Some(z);
            }
        });
    });

    let apply_zenoh = move |_| {
        let endpoints: Vec<String> = zenoh_connect
            .get_untracked()
            .split([',', '\n'])
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect();
        let cfg = ZenohStreamConfig {
            enabled: zenoh_enabled.get_untracked(),
            connect_endpoints: endpoints,
            key_expr: trim_non_empty_str(&zenoh_key.get_untracked()),
            enable_multicast_scouting: zenoh_multicast.get_untracked(),
        };
        ws.with_value(|client| {
            client.send_runtime_command(RuntimeCommand::ConfigureZenoh(cfg));
        });
    };

    view! {
        <section class="drawer-section">
            <div class="section-row">
                <div class="section-title">"Zenoh"</div>
                <label class="checkbox-label">
                    <input
                        type="checkbox"
                        prop:checked=move || zenoh_enabled.get()
                        on:change=move |ev| zenoh_enabled.set(event_target_checked(&ev))
                    />
                    <span>{move || state.locale.get().pick("Enabled", "启用")}</span>
                </label>
            </div>
            <div class="form-grid">
                <label class="field-group">
                    <span class="field-label">
                        {move || state.locale.get().pick("Peers / Routers (optional)", "节点地址（可选）")}
                    </span>
                    <input
                        class="control drawer-input mono"
                        type="text"
                        placeholder="tcp/192.168.1.10:7447"
                        prop:value=move || zenoh_connect.get()
                        on:input=move |ev| zenoh_connect.set(event_target_value(&ev))
                    />
                </label>
                <label class="field-group">
                    <span class="field-label">
                        {move || state.locale.get().pick(
                            "Key expression (optional)",
                            "订阅路径（留空按设备前缀）",
                        )}
                    </span>
                    <input
                        class="control drawer-input mono"
                        type="text"
                        placeholder=move || {
                            default_zenoh_key_for_prefix(&state.runtime.get().host_prefix)
                        }
                        prop:value=move || zenoh_key.get()
                        on:input=move |ev| zenoh_key.set(event_target_value(&ev))
                    />
                </label>
                <div class="section-row">
                    <label class="checkbox-label">
                        <input
                            type="checkbox"
                            prop:checked=move || zenoh_multicast.get()
                            on:change=move |ev| {
                                zenoh_multicast.set(event_target_checked(&ev))
                            }
                        />
                        <span>{move || state.locale.get().pick("LAN multicast discovery", "局域网自动发现")}</span>
                    </label>
                    <button
                        type="button"
                        class="drawer-btn primary"
                        on:click=apply_zenoh
                    >
                        {move || state.locale.get().pick("Save Zenoh", "保存 Zenoh")}
                    </button>
                </div>
            </div>
        </section>
    }
}

#[component]
pub(super) fn SocketFormSection(
    state: ViewerState,
    ws: StoredValue<WsClient, LocalStorage>,
    form: SocketFormSignals,
) -> impl IntoView {
    let submit_socket = move |_| {
        let Some(bind_addr) = trim_non_empty_str(&form.bind.get_untracked()) else {
            let l = state.locale.get_untracked();
            form.feedback.set(Some(
                l.pick(
                    "Enter a listen address, e.g. 0.0.0.0:9870",
                    "请填写监听地址，例如 0.0.0.0:9870",
                )
                .to_string(),
            ));
            return;
        };
        form.feedback.set(None);
        let cfg = SocketStreamConfig {
            id: form.editing_id.get_untracked(),
            kind: form.kind.get_untracked(),
            bind_addr,
            encoding: form.encoding.get_untracked(),
            framing: form.framing.get_untracked(),
            default_topic: trim_non_empty_str(&form.default_topic.get_untracked()),
            host_prefix: trim_non_empty_str(&form.host_prefix.get_untracked()),
        };
        ws.with_value(|client| {
            client.send_runtime_command(RuntimeCommand::AddSocketStream(cfg));
        });
        form.editing_id.set(None);
    };

    view! {
        <section class="drawer-section">
            <div class="section-row">
                <div class="section-title">
                    {move || {
                        let l = state.locale.get();
                        match form.editing_id.get() {
                            Some(id) => match l {
                                Locale::En => format!("Edit Listener ({id})"),
                                Locale::Zh => format!("编辑监听（{id}）"),
                            },
                            None => l
                                .pick("Add UDP / TCP Listener", "添加 UDP / TCP 监听")
                                .to_string(),
                        }
                    }}
                </div>
                <Show when=move || form.editing_id.get().is_some()>
                    <button
                        type="button"
                        class="drawer-btn compact"
                        on:click=move |_| form.reset_editing()
                    >
                        {move || state.locale.get().pick("Cancel", "取消")}
                    </button>
                </Show>
            </div>
            <div class="form-grid">
                <div class="form-two-col">
                    <label class="field-group">
                        <span class="field-label">{move || state.locale.get().pick("Protocol", "协议")}</span>
                        <select
                            class="control drawer-select"
                            prop:value=move || form.kind.get().as_str()
                            on:change=move |ev| {
                                let next = SocketKind::parse_str(&event_target_value(&ev));
                                if form.editing_id.get_untracked().is_none() {
                                    if next == SocketKind::Tcp
                                        && form.bind.get_untracked() == "0.0.0.0:9870"
                                    {
                                        form.bind.set("0.0.0.0:9871".to_string());
                                    } else if next == SocketKind::Udp
                                        && form.bind.get_untracked() == "0.0.0.0:9871"
                                    {
                                        form.bind.set("0.0.0.0:9870".to_string());
                                    }
                                }
                                form.kind.set(next);
                            }
                        >
                            <option value="udp">{move || state.locale.get().pick("UDP (Unicast / Multicast)", "UDP（单播/组播）")}</option>
                            <option value="tcp">{move || state.locale.get().pick("TCP Server", "TCP 服务端")}</option>
                        </select>
                    </label>
                    <label class="field-group">
                        <span class="field-label">{move || state.locale.get().pick("Listen Address", "监听地址")}</span>
                        <input
                            class="control drawer-input mono"
                            type="text"
                            placeholder="0.0.0.0:9870"
                            prop:value=move || form.bind.get()
                            on:input=move |ev| form.bind.set(event_target_value(&ev))
                        />
                    </label>
                </div>

                <div class="form-two-col">
                    <label class="field-group">
                        <span class="field-label">{move || state.locale.get().pick("Encoding", "数据格式")}</span>
                        <select
                            class="control drawer-select"
                            prop:value=move || form.encoding.get().as_str()
                            on:change=move |ev| {
                                form.encoding
                                    .set(PayloadEncoding::parse_str(&event_target_value(&ev)))
                            }
                        >
                            <option value="auto">{move || state.locale.get().pick("Auto", "自动")}</option>
                            <option value="protobuf">"Protobuf"</option>
                            <option value="flatbuffers">"FlatBuffers"</option>
                            <option value="json">"JSON"</option>
                            <option value="msgpack">"MessagePack"</option>
                            <option value="text">{move || state.locale.get().pick("Plain Text", "纯文本")}</option>
                        </select>
                    </label>
                    <label class="field-group">
                        <span class="field-label">{move || state.locale.get().pick("Packet Framing", "拆包方式")}</span>
                        <select
                            class="control drawer-select"
                            prop:value=move || form.framing.get().as_str()
                            on:change=move |ev| {
                                form.framing
                                    .set(SocketFraming::parse_str(&event_target_value(&ev)))
                            }
                        >
                            <option value="auto">{move || state.locale.get().pick("Auto", "自动")}</option>
                            <option value="datagram">{move || state.locale.get().pick("Single Datagram", "单个数据包")}</option>
                            <option value="newline">{move || state.locale.get().pick("Newline", "按行分隔")}</option>
                            <option value="length_prefixed_u32">{move || state.locale.get().pick("4-byte BE Length", "4 字节长度头（大端）")}</option>
                            <option value="topic_prefix_nul">{move || state.locale.get().pick("topic\\0payload", "topic\\0payload（NUL 分隔）")}</option>
                            <option value="topic_prefix_u16">"[u16 len] topic + payload"</option>
                        </select>
                    </label>
                </div>

                <div class="form-two-col">
                    <label class="field-group">
                        <span class="field-label">{move || state.locale.get().pick("Default Topic (optional)", "默认话题（可选）")}</span>
                        <input
                            class="control drawer-input mono"
                            type="text"
                            placeholder="awakelion/sensor-01/imu"
                            prop:value=move || form.default_topic.get()
                            on:input=move |ev| form.default_topic.set(event_target_value(&ev))
                        />
                    </label>
                    <label class="field-group">
                        <span class="field-label">{move || state.locale.get().pick("Host Prefix (optional)", "设备前缀（可选）")}</span>
                        <input
                            class="control drawer-input mono"
                            type="text"
                            placeholder=move || state.locale.get().pick("Use global prefix", "默认使用全局前缀")
                            prop:value=move || form.host_prefix.get()
                            on:input=move |ev| form.host_prefix.set(event_target_value(&ev))
                        />
                    </label>
                </div>

                {move || form.feedback.get().map(|msg| view! { <div class="drawer-error">{msg}</div> })}

                <div class="section-row end">
                    <button
                        type="button"
                        class="drawer-btn primary"
                        on:click=submit_socket
                    >
                        {move || {
                            let l = state.locale.get();
                            if form.editing_id.get().is_some() {
                                l.pick("Save & Restart", "保存并重启")
                            } else {
                                l.pick("Add Listener", "添加监听")
                            }
                        }}
                    </button>
                </div>
            </div>
        </section>
    }
}
