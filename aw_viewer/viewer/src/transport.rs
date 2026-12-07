use std::cell::RefCell;
use std::rc::Rc;

use awakelion_protocol::{
    RuntimeCommand, WireFrame, decode_binary, decode_text, encode_text, resolve_viewer_ws_url,
};
use gloo_timers::callback::Timeout;
use leptos::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;
use web_sys::{BinaryType, CloseEvent, ErrorEvent, MessageEvent, WebSocket};

use crate::state::{ConnectionStatus, ViewerState};

const INITIAL_RECONNECT_MS: u32 = 1000;
const MAX_RECONNECT_MS: u32 = 10_000;

struct ActiveSocket {
    socket: WebSocket,
    _on_open: Closure<dyn FnMut()>,
    _on_message: Closure<dyn FnMut(MessageEvent)>,
    _on_error: Closure<dyn FnMut(ErrorEvent)>,
    _on_close: Closure<dyn FnMut(CloseEvent)>,
}

impl ActiveSocket {
    fn detach_and_close(self) {
        self.socket.set_onopen(None);
        self.socket.set_onmessage(None);
        self.socket.set_onerror(None);
        self.socket.set_onclose(None);
        if self.socket.ready_state() != WebSocket::CLOSED {
            let _ = self.socket.close();
        }
    }
}

struct WsClientInner {
    url: String,
    state: ViewerState,
    generation: u64,
    stopped: bool,
    reconnect_delay_ms: u32,
    reconnect_timer: Option<Timeout>,
    active: Option<ActiveSocket>,
}

#[derive(Clone)]
pub struct WsClient {
    inner: Rc<RefCell<WsClientInner>>,
}

impl WsClient {
    pub fn new(state: ViewerState) -> Self {
        let url = resolve_browser_ws_url();
        Self {
            inner: Rc::new(RefCell::new(WsClientInner {
                url,
                state,
                generation: 0,
                stopped: true,
                reconnect_delay_ms: INITIAL_RECONNECT_MS,
                reconnect_timer: None,
                active: None,
            })),
        }
    }

    pub fn start(&self) {
        {
            let mut inner = self.inner.borrow_mut();
            if !inner.stopped {
                return;
            }
            inner.stopped = false;
        }
        self.connect();
    }

    pub fn refresh(&self) {
        {
            let mut inner = self.inner.borrow_mut();
            inner.stopped = false;
            inner.reconnect_delay_ms = INITIAL_RECONNECT_MS;
            inner.reconnect_timer = None;
            inner.generation += 1;
            if let Some(old) = inner.active.take() {
                old.detach_and_close();
            }
        }
        self.connect();
    }

    pub fn stop(&self) {
        let mut inner = self.inner.borrow_mut();
        inner.stopped = true;
        inner.reconnect_timer = None;
        inner.generation += 1;
        if let Some(old) = inner.active.take() {
            old.detach_and_close();
        }
        inner
            .state
            .connection_status
            .set(ConnectionStatus::Disconnected);
    }

    pub fn send_frame(&self, frame: &WireFrame) -> bool {
        let Ok(payload) = encode_text(frame) else {
            return false;
        };
        let inner = self.inner.borrow();
        let Some(active) = &inner.active else {
            return false;
        };
        if active.socket.ready_state() != WebSocket::OPEN {
            return false;
        }
        active.socket.send_with_str(&payload).is_ok()
    }

    pub fn send_runtime_command(&self, command: RuntimeCommand) -> bool {
        self.send_frame(&WireFrame::RuntimeCommand { command })
    }

    fn connect(&self) {
        let (url, current_gen, state) = {
            let mut inner = self.inner.borrow_mut();
            if inner.stopped {
                return;
            }
            inner.reconnect_timer = None;
            inner.generation += 1;
            inner
                .state
                .connection_status
                .set(ConnectionStatus::Connecting);
            (inner.url.clone(), inner.generation, inner.state)
        };

        let socket = match WebSocket::new(&url) {
            Ok(ws) => ws,
            Err(_) => {
                state.connection_status.set(ConnectionStatus::Disconnected);
                self.schedule_reconnect();
                return;
            }
        };
        socket.set_binary_type(BinaryType::Arraybuffer);

        let open_client = self.clone();
        let on_open = Closure::<dyn FnMut()>::new(move || {
            let mut inner = open_client.inner.borrow_mut();
            if inner.stopped || inner.generation != current_gen {
                return;
            }
            inner.reconnect_delay_ms = INITIAL_RECONNECT_MS;
            inner
                .state
                .connection_status
                .set(ConnectionStatus::Connected);
        });

        let msg_client = self.clone();
        let on_message = Closure::<dyn FnMut(MessageEvent)>::new(move |event: MessageEvent| {
            let current_state = {
                let inner = msg_client.inner.borrow();
                if inner.stopped || inner.generation != current_gen {
                    return;
                }
                inner.state
            };
            handle_ws_event(current_state, event);
        });

        let err_client = self.clone();
        let on_error = Closure::<dyn FnMut(ErrorEvent)>::new(move |_event: ErrorEvent| {
            err_client.handle_disconnect(current_gen);
        });

        let close_client = self.clone();
        let on_close = Closure::<dyn FnMut(CloseEvent)>::new(move |_event: CloseEvent| {
            close_client.handle_disconnect(current_gen);
        });

        socket.set_onopen(Some(on_open.as_ref().unchecked_ref()));
        socket.set_onmessage(Some(on_message.as_ref().unchecked_ref()));
        socket.set_onerror(Some(on_error.as_ref().unchecked_ref()));
        socket.set_onclose(Some(on_close.as_ref().unchecked_ref()));

        let mut inner = self.inner.borrow_mut();
        if inner.stopped || inner.generation != current_gen {
            ActiveSocket {
                socket,
                _on_open: on_open,
                _on_message: on_message,
                _on_error: on_error,
                _on_close: on_close,
            }
            .detach_and_close();
            return;
        }
        inner.active = Some(ActiveSocket {
            socket,
            _on_open: on_open,
            _on_message: on_message,
            _on_error: on_error,
            _on_close: on_close,
        });
    }

    fn handle_disconnect(&self, expected_gen: u64) {
        let should_reconnect = {
            let mut inner = self.inner.borrow_mut();
            if inner.stopped || inner.generation != expected_gen {
                return;
            }
            if let Some(old) = inner.active.take() {
                old.detach_and_close();
            }
            inner
                .state
                .connection_status
                .set(ConnectionStatus::Disconnected);
            inner.reconnect_timer.is_none()
        };

        if should_reconnect {
            self.schedule_reconnect();
        }
    }

    fn schedule_reconnect(&self) {
        let mut inner = self.inner.borrow_mut();
        if inner.stopped || inner.reconnect_timer.is_some() {
            return;
        }
        let delay = inner.reconnect_delay_ms;
        inner.reconnect_delay_ms = (delay.saturating_mul(2)).min(MAX_RECONNECT_MS);

        let client = self.clone();
        inner.reconnect_timer = Some(Timeout::new(delay, move || {
            client.inner.borrow_mut().reconnect_timer = None;
            client.connect();
        }));
    }
}

fn handle_ws_event(state: ViewerState, event: MessageEvent) {
    let data = event.data();
    let decoded = if let Ok(buf) = data.clone().dyn_into::<js_sys::ArrayBuffer>() {
        let bytes = js_sys::Uint8Array::new(&buf).to_vec();
        decode_binary(&bytes)
    } else if let Ok(text) = data.dyn_into::<js_sys::JsString>() {
        let raw: String = text.into();
        decode_text(&raw)
    } else {
        return;
    };

    match decoded {
        Ok(WireFrame::Log(record)) => state.push_log(record),
        Ok(WireFrame::Topic(sample)) => state.push_topic(sample),
        Ok(WireFrame::ClientDirectory { clients }) => state.update_clients(clients),
        Ok(WireFrame::RuntimeConfig { state: cfg }) => state.runtime.set(cfg),
        Ok(
            WireFrame::Hello { .. }
            | WireFrame::Control(_)
            | WireFrame::Subscribe(_)
            | WireFrame::RuntimeCommand { .. },
        )
        | Err(_) => {}
    }
}

fn resolve_browser_ws_url() -> String {
    let href = web_sys::window()
        .and_then(|w| w.location().href().ok())
        .unwrap_or_else(|| "http://127.0.0.1:1234/".to_string());

    let configured = option_env!("AWAKELION_WS_URL");
    resolve_viewer_ws_url(configured, &href)
        .unwrap_or_else(|_| "ws://127.0.0.1:1234/ws?role=viewer".to_string())
}
