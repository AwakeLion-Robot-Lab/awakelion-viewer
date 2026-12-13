use std::cell::RefCell;
use std::rc::Rc;

use awakelion_protocol::{
    RuntimeCommand, SchemaConfigSnapshot, SchemaKind, SchemaSourceFile, TopicTypeBinding,
};
use leptos::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;
use web_sys::{FileReader, HtmlInputElement};

use super::trim_non_empty_str;
use crate::i18n::Locale;
use crate::state::ViewerState;
use crate::transport::WsClient;

type FileLoadSlot = Rc<RefCell<Option<Closure<dyn FnMut()>>>>;

fn schema_snapshot(state: ViewerState, kind: SchemaKind) -> SchemaConfigSnapshot {
    state.runtime.with(|rt| rt.schema(kind).clone())
}

fn schema_snapshot_untracked(state: ViewerState, kind: SchemaKind) -> SchemaConfigSnapshot {
    state.runtime.with_untracked(|rt| rt.schema(kind).clone())
}

fn default_filename(kind: SchemaKind) -> &'static str {
    match kind {
        SchemaKind::Protobuf => "telemetry.proto",
        SchemaKind::FlatBuffers => "telemetry.fbs",
    }
}

fn editor_placeholder(kind: SchemaKind) -> &'static str {
    match kind {
        SchemaKind::Protobuf => {
            "syntax = \"proto3\";\npackage awakelion;\n\nmessage Imu {\n  double timestamp = 1;\n  double ax = 2;\n  double gz = 3;\n}"
        }
        SchemaKind::FlatBuffers => {
            "namespace awakelion;\n\ntable Imu {\n  timestamp: double;\n  ax: double;\n  gz: double;\n}\n\nroot_type Imu;"
        }
    }
}

fn chip_class(kind: SchemaKind) -> &'static str {
    match kind {
        SchemaKind::Protobuf => "proto-chip",
        SchemaKind::FlatBuffers => "proto-chip fb-chip",
    }
}

#[component]
pub(super) fn SchemaTabSection(
    state: ViewerState,
    ws: StoredValue<WsClient, LocalStorage>,
    kind: SchemaKind,
) -> impl IntoView {
    let ext = kind.file_extension();
    let filename = RwSignal::new(default_filename(kind).to_string());
    let source = RwSignal::new(String::new());
    let default_type = RwSignal::new(String::new());
    let use_embedded_ts = RwSignal::new(true);
    let ts_field = RwSignal::new("timestamp".to_string());
    let bindings = RwSignal::new(Vec::<TopicTypeBinding>::new());
    let new_pattern = RwSignal::new("**/imu".to_string());
    let new_type = RwSignal::new(String::new());
    let feedback = RwSignal::new(Option::<String>::None);

    let last_synced = StoredValue::new_local(Option::<SchemaConfigSnapshot>::None);
    Effect::new(move |_| {
        let cfg = schema_snapshot(state, kind);
        last_synced.update_value(|prev| {
            if prev.as_ref() != Some(&cfg) {
                default_type.set(cfg.default_message_type.clone().unwrap_or_default());
                use_embedded_ts.set(cfg.use_embedded_timestamp);
                ts_field.set(cfg.timestamp_field.clone());
                bindings.set(cfg.bindings.clone());
                if new_type.get_untracked().is_empty()
                    && let Some(first) = cfg.message_types.first()
                {
                    new_type.set(first.clone());
                }
                *prev = Some(cfg);
            }
        });
    });

    let compile_editor = move |_| {
        let name = filename.get_untracked().trim().to_string();
        let content = source.get_untracked();
        if name.is_empty() || content.trim().is_empty() {
            let msg = match state.locale.get_untracked() {
                Locale::En => format!("Enter a filename and {ext} content"),
                Locale::Zh => format!("请填写文件名和 {ext} 内容"),
            };
            feedback.set(Some(msg));
            return;
        }
        feedback.set(None);
        ws.with_value(|client| {
            client.send_runtime_command(RuntimeCommand::UpsertSchemaFiles {
                kind,
                files: vec![SchemaSourceFile { name, content }],
                replace: false,
            });
        });
    };

    let on_file_pick = move |ev: leptos::ev::Event| {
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

        let batch: Rc<RefCell<(usize, Vec<SchemaSourceFile>)>> = Rc::new(RefCell::new((
            count as usize,
            Vec::with_capacity(count as usize),
        )));

        let finish_one = move |batch_ref: &Rc<RefCell<(usize, Vec<SchemaSourceFile>)>>| {
            let ready_batch = {
                let mut guard = batch_ref.borrow_mut();
                guard.0 = guard.0.saturating_sub(1);
                if guard.0 == 0 && !guard.1.is_empty() {
                    Some(std::mem::take(&mut guard.1))
                } else {
                    None
                }
            };
            if let Some(files) = ready_batch {
                feedback.set(None);
                ws.with_value(|client| {
                    client.send_runtime_command(RuntimeCommand::UpsertSchemaFiles {
                        kind,
                        files,
                        replace: false,
                    });
                });
            }
        };

        for idx in 0..count {
            let Some(file) = files.get(idx) else {
                finish_one(&batch);
                continue;
            };
            let file_name = file.name();
            let Ok(reader) = FileReader::new() else {
                finish_one(&batch);
                continue;
            };
            let reader_clone = reader.clone();
            let name_for_cb = file_name.clone();
            let batch_clone = Rc::clone(&batch);
            let holder: FileLoadSlot = Rc::new(RefCell::new(None));
            let holder_clone = Rc::clone(&holder);
            let onload = Closure::<dyn FnMut()>::new(move || {
                if let Ok(result) = reader_clone.result()
                    && let Some(content) = result.as_string()
                {
                    filename.set(name_for_cb.clone());
                    source.set(content.clone());
                    batch_clone.borrow_mut().1.push(SchemaSourceFile {
                        name: name_for_cb.clone(),
                        content,
                    });
                }
                finish_one(&batch_clone);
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
                finish_one(&batch);
            }
        }
        input.set_value("");
    };

    let save_bindings = move |next_bindings: Vec<TopicTypeBinding>| {
        ws.with_value(|client| {
            client.send_runtime_command(RuntimeCommand::ConfigureSchemaBindings {
                kind,
                default_message_type: trim_non_empty_str(&default_type.get_untracked()),
                bindings: next_bindings,
                use_embedded_timestamp: use_embedded_ts.get_untracked(),
                timestamp_field: ts_field.get_untracked(),
            });
        });
    };

    let on_add_binding = move |_| {
        let pattern = new_pattern.get_untracked().trim().to_string();
        let msg_type = new_type.get_untracked().trim().to_string();
        if pattern.is_empty() || msg_type.is_empty() {
            let l = state.locale.get_untracked();
            feedback.set(Some(
                l.pick(
                    "Enter a topic pattern and choose a message type",
                    "请填写话题匹配规则并选择消息类型",
                )
                .to_string(),
            ));
            return;
        }
        feedback.set(None);
        let mut list = bindings.get_untracked();
        list.retain(|item| item.topic_pattern != pattern);
        list.push(TopicTypeBinding {
            topic_pattern: pattern,
            message_type: msg_type,
        });
        bindings.set(list.clone());
        save_bindings(list);
    };

    let type_label = move || match (kind, state.locale.get()) {
        (SchemaKind::Protobuf, Locale::En) => "Default Message Type",
        (SchemaKind::Protobuf, Locale::Zh) => "默认消息类型",
        (SchemaKind::FlatBuffers, Locale::En) => "Default Root Table",
        (SchemaKind::FlatBuffers, Locale::Zh) => "默认根表类型",
    };

    let type_select_placeholder = move || match (kind, state.locale.get()) {
        (SchemaKind::Protobuf, Locale::En) => "Message type…",
        (SchemaKind::Protobuf, Locale::Zh) => "选择消息类型…",
        (SchemaKind::FlatBuffers, Locale::En) => "Table type…",
        (SchemaKind::FlatBuffers, Locale::Zh) => "选择表类型…",
    };

    view! {
        <section class="drawer-section">
            <div class="section-row">
                <div class="section-title">
                    {move || match state.locale.get() {
                        Locale::En => format!("{ext} Files"),
                        Locale::Zh => format!("{ext} 文件"),
                    }}
                </div>
                <label class="drawer-btn file-upload-btn">
                    {move || match state.locale.get() {
                        Locale::En => format!("Upload {ext}"),
                        Locale::Zh => format!("上传 {ext}"),
                    }}
                    <input
                        type="file"
                        accept=ext
                        multiple=true
                        class="hidden-file-input"
                        on:change=on_file_pick
                    />
                </label>
            </div>

            <div class="proto-file-chips">
                <Show
                    when=move || !schema_snapshot(state, kind).files.is_empty()
                    fallback=move || view! {
                        <span class="field-hint">
                            {move || match state.locale.get() {
                                Locale::En => format!("No {ext} files"),
                                Locale::Zh => format!("未加载 {ext} 文件"),
                            }}
                        </span>
                    }
                >
                    <For
                        each=move || schema_snapshot(state, kind).files
                        key=|name| name.clone()
                        children=move |name| {
                            let open_name = name.clone();
                            let del_name = name.clone();
                            view! {
                                <span class=chip_class(kind)>
                                    <button
                                        type="button"
                                        class="chip-open"
                                        title=move || state.locale.get().pick(
                                            "View or edit file",
                                            "查看或编辑",
                                        )
                                        on:click=move |_| {
                                            let target = open_name.clone();
                                            let snap = schema_snapshot_untracked(state, kind);
                                            if let Some(src) = snap
                                                .sources
                                                .iter()
                                                .find(|s| s.name == target)
                                            {
                                                filename.set(src.name.clone());
                                                source.set(src.content.clone());
                                            }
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
                                                    RuntimeCommand::RemoveSchemaFile {
                                                        kind,
                                                        name: target,
                                                    },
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
                schema_snapshot(state, kind).last_error.map(|err| {
                    view! { <div class="drawer-error">{err}</div> }
                })
            }}
            {move || feedback.get().map(|msg| view! { <div class="drawer-error">{msg}</div> })}

            <div class="form-grid">
                <div class="inline-form">
                    <input
                        class="control drawer-input mono"
                        type="text"
                        placeholder=default_filename(kind)
                        prop:value=move || filename.get()
                        on:input=move |ev| filename.set(event_target_value(&ev))
                    />
                    <button
                        type="button"
                        class="drawer-btn primary"
                        on:click=compile_editor
                    >
                        {move || state.locale.get().pick("Compile", "编译加载")}
                    </button>
                </div>
                <textarea
                    class="control drawer-textarea mono"
                    rows="7"
                    spellcheck="false"
                    placeholder=editor_placeholder(kind)
                    prop:value=move || source.get()
                    on:input=move |ev| source.set(event_target_value(&ev))
                ></textarea>
            </div>
        </section>

        <section class="drawer-section">
            <div class="section-title">
                {move || state.locale.get().pick("Topic Bindings", "话题类型绑定")}
            </div>
            <div class="form-grid">
                <label class="field-group">
                    <span class="field-label">{type_label}</span>
                    <select
                        class="control drawer-select mono"
                        prop:value=move || default_type.get()
                        on:change=move |ev| {
                            default_type.set(event_target_value(&ev));
                            save_bindings(bindings.get_untracked());
                        }
                    >
                        <option value="">
                            {move || state.locale.get().pick(
                                "None (use topic bindings)",
                                "无（按话题绑定解析）",
                            )}
                        </option>
                        <For
                            each=move || schema_snapshot(state, kind).message_types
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
                            prop:checked=move || use_embedded_ts.get()
                            on:change=move |ev| {
                                use_embedded_ts.set(event_target_checked(&ev));
                                save_bindings(bindings.get_untracked());
                            }
                        />
                        <span>{move || state.locale.get().pick("Timestamp field", "使用消息内时间戳")}</span>
                    </label>
                    <input
                        class="control drawer-input mono"
                        type="text"
                        placeholder="timestamp"
                        prop:value=move || ts_field.get()
                        on:input=move |ev| ts_field.set(event_target_value(&ev))
                        on:change=move |_| save_bindings(bindings.get_untracked())
                    />
                </div>

                <div class="binding-add-row">
                    <input
                        class="control drawer-input mono"
                        type="text"
                        placeholder="**/imu"
                        prop:value=move || new_pattern.get()
                        on:input=move |ev| new_pattern.set(event_target_value(&ev))
                    />
                    <select
                        class="control drawer-select mono"
                        prop:value=move || new_type.get()
                        on:change=move |ev| new_type.set(event_target_value(&ev))
                    >
                        <option value="">{type_select_placeholder}</option>
                        <For
                            each=move || schema_snapshot(state, kind).message_types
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
                        each=move || bindings.get()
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
                                            let mut next = bindings.get_untracked();
                                            next.retain(|item| item.topic_pattern != pattern_to_remove);
                                            bindings.set(next.clone());
                                            save_bindings(next);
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
