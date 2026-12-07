use std::cell::RefCell;
use std::rc::Rc;

use awakelion_protocol::{
    ProtoSourceFile, ProtobufConfigSnapshot, RuntimeCommand, TopicTypeBinding,
};
use leptos::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;
use web_sys::{FileReader, HtmlInputElement};

use super::trim_non_empty_str;
use crate::state::ViewerState;
use crate::transport::WsClient;

type FileLoadSlot = Rc<RefCell<Option<Closure<dyn FnMut()>>>>;

#[component]
pub(super) fn ProtobufTabSection(
    state: ViewerState,
    ws: StoredValue<WsClient, LocalStorage>,
) -> impl IntoView {
    let proto_filename = RwSignal::new("telemetry.proto".to_string());
    let proto_source = RwSignal::new(String::new());
    let pb_default_type = RwSignal::new(String::new());
    let pb_use_embedded_ts = RwSignal::new(true);
    let pb_ts_field = RwSignal::new("timestamp".to_string());
    let pb_bindings = RwSignal::new(Vec::<TopicTypeBinding>::new());
    let pb_new_pattern = RwSignal::new("**/imu".to_string());
    let pb_new_type = RwSignal::new(String::new());
    let proto_feedback = RwSignal::new(Option::<String>::None);

    let last_synced = StoredValue::new_local(Option::<ProtobufConfigSnapshot>::None);
    Effect::new(move |_| {
        let pb = state.runtime.with(|rt| rt.protobuf.clone());
        last_synced.update_value(|prev| {
            if prev.as_ref() != Some(&pb) {
                pb_default_type.set(pb.default_message_type.clone().unwrap_or_default());
                pb_use_embedded_ts.set(pb.use_embedded_timestamp);
                pb_ts_field.set(pb.timestamp_field.clone());
                pb_bindings.set(pb.bindings.clone());
                if pb_new_type.get_untracked().is_empty()
                    && let Some(first) = pb.message_types.first()
                {
                    pb_new_type.set(first.clone());
                }
                *prev = Some(pb);
            }
        });
    });

    let compile_proto_editor = move |_| {
        let name = proto_filename.get_untracked().trim().to_string();
        let content = proto_source.get_untracked();
        if name.is_empty() || content.trim().is_empty() {
            let l = state.locale.get_untracked();
            proto_feedback.set(Some(
                l.pick(
                    "Enter a filename and .proto content",
                    "请填写文件名和 .proto 内容",
                )
                .to_string(),
            ));
            return;
        }
        proto_feedback.set(None);
        ws.with_value(|client| {
            client.send_runtime_command(RuntimeCommand::UpsertProtoFiles {
                files: vec![ProtoSourceFile { name, content }],
                replace: false,
            });
        });
    };

    // Batch all selected .proto files into a single UpsertProtoFiles command so cross-file imports compile atomically.
    let on_proto_file_pick = move |ev: leptos::ev::Event| {
        let Some(target) = ev.target() else {
            return;
        };
        let Ok(input) = target.dyn_into::<HtmlInputElement>() else {
            return;
        };
        let Some(files) = input.files() else {
            return;
        };
        let count = files.length();
        if count == 0 {
            return;
        }

        let batch: Rc<RefCell<(usize, Vec<ProtoSourceFile>)>> = Rc::new(RefCell::new((
            count as usize,
            Vec::with_capacity(count as usize),
        )));

        for idx in 0..count {
            let Some(file) = files.get(idx) else {
                let mut state_ref = batch.borrow_mut();
                state_ref.0 = state_ref.0.saturating_sub(1);
                continue;
            };
            let file_name = file.name();
            let Ok(reader) = FileReader::new() else {
                let mut state_ref = batch.borrow_mut();
                state_ref.0 = state_ref.0.saturating_sub(1);
                continue;
            };
            let reader_clone = reader.clone();
            let name_for_cb = file_name.clone();
            let batch_clone = Rc::clone(&batch);
            let holder: FileLoadSlot = Rc::new(RefCell::new(None));
            let holder_clone = Rc::clone(&holder);
            let onload = Closure::<dyn FnMut()>::new(move || {
                let mut ready_batch: Option<Vec<ProtoSourceFile>> = None;
                {
                    let mut state_ref = batch_clone.borrow_mut();
                    if let Ok(result) = reader_clone.result()
                        && let Some(content) = result.as_string()
                    {
                        proto_filename.set(name_for_cb.clone());
                        proto_source.set(content.clone());
                        state_ref.1.push(ProtoSourceFile {
                            name: name_for_cb.clone(),
                            content,
                        });
                    }
                    state_ref.0 = state_ref.0.saturating_sub(1);
                    if state_ref.0 == 0 && !state_ref.1.is_empty() {
                        ready_batch = Some(std::mem::take(&mut state_ref.1));
                    }
                }
                if let Some(files) = ready_batch {
                    proto_feedback.set(None);
                    ws.with_value(|client| {
                        client.send_runtime_command(RuntimeCommand::UpsertProtoFiles {
                            files,
                            replace: false,
                        });
                    });
                }
                reader_clone.set_onload(None);
                reader_clone.set_onerror(None);
                holder_clone.borrow_mut().take();
            });
            reader.set_onload(Some(onload.as_ref().unchecked_ref()));
            reader.set_onerror(Some(onload.as_ref().unchecked_ref()));
            *holder.borrow_mut() = Some(onload);
            if reader.read_as_text(&file).is_err() {
                reader.set_onload(None);
                reader.set_onerror(None);
                holder.borrow_mut().take();
                let mut state_ref = batch.borrow_mut();
                state_ref.0 = state_ref.0.saturating_sub(1);
            }
        }
        input.set_value("");
    };

    let save_pb_bindings = move |next_bindings: Vec<TopicTypeBinding>| {
        ws.with_value(|client| {
            client.send_runtime_command(RuntimeCommand::ConfigureProtobufBindings {
                default_message_type: trim_non_empty_str(&pb_default_type.get_untracked()),
                bindings: next_bindings,
                use_embedded_timestamp: pb_use_embedded_ts.get_untracked(),
                timestamp_field: pb_ts_field.get_untracked(),
            });
        });
    };

    let on_add_binding = move |_| {
        let pattern = pb_new_pattern.get_untracked().trim().to_string();
        let msg_type = pb_new_type.get_untracked().trim().to_string();
        if pattern.is_empty() || msg_type.is_empty() {
            let l = state.locale.get_untracked();
            proto_feedback.set(Some(
                l.pick(
                    "Enter a topic pattern and choose a message type",
                    "请填写主题匹配规则并选择消息类型",
                )
                .to_string(),
            ));
            return;
        }
        proto_feedback.set(None);
        let mut list = pb_bindings.get_untracked();
        list.retain(|item| item.topic_pattern != pattern);
        list.push(TopicTypeBinding {
            topic_pattern: pattern,
            message_type: msg_type,
        });
        pb_bindings.set(list.clone());
        save_pb_bindings(list);
    };

    view! {
        <section class="drawer-section">
            <div class="section-row">
                <div class="section-title">
                    {move || state.locale.get().pick(".proto Files", ".proto 文件")}
                </div>
                <label class="drawer-btn file-upload-btn">
                    {move || state.locale.get().pick("Upload .proto", "上传 .proto")}
                    <input
                        type="file"
                        accept=".proto"
                        multiple=true
                        class="hidden-file-input"
                        on:change=on_proto_file_pick
                    />
                </label>
            </div>

            <div class="proto-file-chips">
                <Show
                    when=move || !state.runtime.with(|r| r.protobuf.files.is_empty())
                    fallback=move || view! {
                        <span class="field-hint">
                            {move || state.locale.get().pick("No .proto files", "未加载 .proto 文件")}
                        </span>
                    }
                >
                    <For
                        each=move || state.runtime.get().protobuf.files
                        key=|name| name.clone()
                        children=move |name| {
                            let open_name = name.clone();
                            let del_name = name.clone();
                            view! {
                                <span class="proto-chip">
                                    <button
                                        type="button"
                                        class="chip-open"
                                        title=move || state.locale.get().pick(
                                            "View or edit file",
                                            "查看或编辑",
                                        )
                                        on:click=move |_| {
                                            let target = open_name.clone();
                                            state.runtime.with(|rt| {
                                                if let Some(src) = rt
                                                    .protobuf
                                                    .sources
                                                    .iter()
                                                    .find(|s| s.name == target)
                                                {
                                                    proto_filename.set(src.name.clone());
                                                    proto_source.set(src.content.clone());
                                                }
                                            });
                                        }
                                    >
                                        {name}
                                    </button>
                                    <button
                                        type="button"
                                        class="chip-remove"
                                        aria-label=move || state.locale.get().pick("Remove file", "删除文件")
                                        on:click=move |_| {
                                            let target = del_name.clone();
                                            ws.with_value(|client| {
                                                client.send_runtime_command(
                                                    RuntimeCommand::RemoveProtoFile { name: target },
                                                );
                                            });
                                        }
                                    >
                                        "×"
                                    </button>
                                </span>
                            }
                        }
                    />
                </Show>
            </div>

            {move || {
                state.runtime.get().protobuf.last_error.map(|err| {
                    view! { <div class="drawer-error">{err}</div> }
                })
            }}
            {move || proto_feedback.get().map(|msg| view! { <div class="drawer-error">{msg}</div> })}

            <div class="form-grid">
                <div class="inline-form">
                    <input
                        class="control drawer-input mono"
                        type="text"
                        placeholder="telemetry.proto"
                        prop:value=move || proto_filename.get()
                        on:input=move |ev| proto_filename.set(event_target_value(&ev))
                    />
                    <button
                        type="button"
                        class="drawer-btn primary"
                        on:click=compile_proto_editor
                    >
                        {move || state.locale.get().pick("Compile", "编译加载")}
                    </button>
                </div>
                <textarea
                    class="control drawer-textarea mono"
                    rows="7"
                    spellcheck="false"
                    placeholder="syntax = \"proto3\";\npackage awakelion;\n\nmessage Imu {\n  double timestamp = 1;\n  double ax = 2;\n  double gz = 3;\n}"
                    prop:value=move || proto_source.get()
                    on:input=move |ev| proto_source.set(event_target_value(&ev))
                ></textarea>
            </div>
        </section>

        <section class="drawer-section">
            <div class="section-title">
                {move || state.locale.get().pick("Topic Bindings", "主题类型绑定")}
            </div>
            <div class="form-grid">
                <label class="field-group">
                    <span class="field-label">
                        {move || state.locale.get().pick("Default Message Type", "默认消息类型")}
                    </span>
                    <select
                        class="control drawer-select mono"
                        prop:value=move || pb_default_type.get()
                        on:change=move |ev| {
                            pb_default_type.set(event_target_value(&ev));
                            save_pb_bindings(pb_bindings.get_untracked());
                        }
                    >
                        <option value="">
                            {move || state.locale.get().pick(
                                "None (use topic bindings)",
                                "无（按主题绑定解析）",
                            )}
                        </option>
                        <For
                            each=move || state.runtime.get().protobuf.message_types
                            key=|t| t.clone()
                            children=move |msg_type| {
                                let value = msg_type.clone();
                                view! { <option value=value>{msg_type}</option> }
                            }
                        />
                    </select>
                </label>

                <div class="form-two-col">
                    <label class="checkbox-label">
                        <input
                            type="checkbox"
                            prop:checked=move || pb_use_embedded_ts.get()
                            on:change=move |ev| {
                                pb_use_embedded_ts.set(event_target_checked(&ev));
                                save_pb_bindings(pb_bindings.get_untracked());
                            }
                        />
                        <span>{move || state.locale.get().pick("Timestamp field", "使用消息内时间戳")}</span>
                    </label>
                    <input
                        class="control drawer-input mono"
                        type="text"
                        placeholder="timestamp"
                        prop:value=move || pb_ts_field.get()
                        on:input=move |ev| pb_ts_field.set(event_target_value(&ev))
                        on:change=move |_| save_pb_bindings(pb_bindings.get_untracked())
                    />
                </div>

                <div class="binding-add-row">
                    <input
                        class="control drawer-input mono"
                        type="text"
                        placeholder="**/imu"
                        prop:value=move || pb_new_pattern.get()
                        on:input=move |ev| pb_new_pattern.set(event_target_value(&ev))
                    />
                    <select
                        class="control drawer-select mono"
                        prop:value=move || pb_new_type.get()
                        on:change=move |ev| pb_new_type.set(event_target_value(&ev))
                    >
                        <option value="">{move || state.locale.get().pick("Message type…", "选择消息类型…")}</option>
                        <For
                            each=move || state.runtime.get().protobuf.message_types
                            key=|t| t.clone()
                            children=move |msg_type| {
                                let value = msg_type.clone();
                                view! { <option value=value>{msg_type}</option> }
                            }
                        />
                    </select>
                    <button
                        type="button"
                        class="drawer-btn primary"
                        on:click=on_add_binding
                    >
                        {move || state.locale.get().pick("Add", "添加")}
                    </button>
                </div>

                <div class="binding-list">
                    <For
                        each=move || pb_bindings.get()
                        key=|b| (b.topic_pattern.clone(), b.message_type.clone())
                        children=move |binding| {
                            let pattern_to_remove = binding.topic_pattern.clone();
                            view! {
                                <div class="binding-row">
                                    <span class="binding-pattern mono">{binding.topic_pattern}</span>
                                    <span class="binding-arrow">"→"</span>
                                    <span class="binding-type mono">{binding.message_type}</span>
                                    <button
                                        type="button"
                                        class="chip-remove"
                                        aria-label=move || state.locale.get().pick("Remove binding", "删除绑定")
                                        on:click=move |_| {
                                            let mut next = pb_bindings.get_untracked();
                                            next.retain(|item| item.topic_pattern != pattern_to_remove);
                                            pb_bindings.set(next.clone());
                                            save_pb_bindings(next);
                                        }
                                    >
                                        "×"
                                    </button>
                                </div>
                            }
                        }
                    />
                </div>
            </div>
        </section>
    }
}
