use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use awakelion_protocol::{ClientRole, PayloadEncoding, TransportKind, decode_binary};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, Query, State};
use axum::http::HeaderMap;
use axum::response::IntoResponse;
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;

use crate::AppState;
use crate::config::MAX_FRAME_BYTES;
use crate::hub::{OutboundFrame, SessionOpenParams, trim_non_empty, wait_for_shutdown};
use crate::ingest::ingest_ws_binary;

#[derive(Debug, Default, Deserialize)]
pub struct WsQuery {
    pub role: Option<ClientRole>,
    pub client: Option<String>,
    pub name: Option<String>,
    pub hostname: Option<String>,
    pub host: Option<String>,
    pub topic: Option<String>,
    pub encoding: Option<String>,
}

fn header_hostname(headers: &HeaderMap) -> Option<String> {
    ["x-awakelion-hostname", "x-hostname"]
        .into_iter()
        .find_map(|name| {
            headers
                .get(name)
                .and_then(|v| v.to_str().ok())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        })
}

pub async fn ws_handler(
    ws: WebSocketUpgrade,
    ConnectInfo(remote_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Query(query): Query<WsQuery>,
    State(state): State<AppState>,
) -> impl IntoResponse {
    let role = query.role.unwrap_or(ClientRole::Legacy);
    let hostname = trim_non_empty(query.hostname)
        .or_else(|| trim_non_empty(query.host))
        .or_else(|| header_hostname(&headers));
    let raw_topic = trim_non_empty(query.topic);
    let raw_encoding = trim_non_empty(query.encoding).map(|raw| PayloadEncoding::parse_str(&raw));

    ws.max_frame_size(MAX_FRAME_BYTES)
        .max_message_size(MAX_FRAME_BYTES)
        .on_upgrade(move |socket| {
            handle_socket(
                socket,
                state,
                SessionOpenParams {
                    role,
                    transport: TransportKind::WebSocket,
                    client_id: query.client,
                    name: query.name,
                    hostname,
                    remote_addr: Some(remote_addr),
                },
                raw_topic,
                raw_encoding,
            )
        })
}

async fn handle_socket(
    socket: WebSocket,
    state: AppState,
    params: SessionOpenParams,
    raw_topic: Option<String>,
    raw_encoding: Option<PayloadEncoding>,
) {
    let remote_addr = params.remote_addr;
    let role = params.role;
    let session = state.hub.open_session(params);
    let guard = session.guard;
    let session_id = guard.session_id();
    let client_id = guard.client_id().to_string();
    let ingress = guard.ingress();
    let mut outbound_rx = session.outbound_rx;
    let mut shutdown_rx = session.shutdown_rx;

    if role == ClientRole::Viewer {
        let runtime_snap = state.streams.snapshot();
        state.hub.send_runtime_config_to(session_id, &runtime_snap);
    }

    tracing::info!(
        session_id,
        client_id = %client_id,
        ?role,
        ?remote_addr,
        "websocket client connected"
    );

    let (mut ws_sender, mut ws_receiver) = socket.split();

    let mut write_task = tokio::spawn(async move {
        loop {
            let frame = tokio::select! {
                biased;
                stopped = wait_for_shutdown(&mut shutdown_rx) => {
                    if stopped {
                        break;
                    }
                    continue;
                }
                maybe_frame = outbound_rx.recv() => match maybe_frame {
                    Some(frame) => frame,
                    None => break,
                }
            };
            let message = match frame {
                OutboundFrame::Text(text) => Message::Text(text.into()),
                OutboundFrame::Binary(bytes) => Message::Binary(bytes.into()),
            };
            if ws_sender.send(message).await.is_err() {
                break;
            }
        }
        let _ = tokio::time::timeout(
            Duration::from_millis(500),
            ws_sender.send(Message::Close(None)),
        )
        .await;
    });

    let streams = Arc::clone(&state.streams);
    let decoder = Arc::clone(&state.decoder);
    let hub = Arc::clone(&state.hub);

    let mut read_task = tokio::spawn(async move {
        while let Some(result) = ws_receiver.next().await {
            match result {
                Ok(Message::Text(text)) => {
                    if let Some(cmd) = ingress.handle_text(text.to_string())
                        && let Err(err) = streams.execute(cmd).await
                    {
                        tracing::warn!(session_id, error = %err, "runtime command failed");
                    }
                }
                Ok(Message::Binary(bytes)) => {
                    let use_raw_decoder = matches!(
                        raw_encoding,
                        Some(PayloadEncoding::Protobuf | PayloadEncoding::FlatBuffers)
                    ) || raw_topic.is_some();
                    let fallback_encoding = if !use_raw_decoder && role != ClientRole::Viewer {
                        decoder
                            .default_binary_encoding()
                            .filter(|_| decode_binary(bytes.as_ref()).is_err())
                    } else {
                        None
                    };
                    if use_raw_decoder || fallback_encoding.is_some() {
                        let topic = raw_topic.as_deref().unwrap_or("ws/binary");
                        let preferred = fallback_encoding
                            .or(raw_encoding)
                            .unwrap_or(PayloadEncoding::Auto);
                        let host_prefix = hub.host_prefix();
                        ingest_ws_binary(
                            &ingress,
                            &decoder,
                            &host_prefix,
                            topic,
                            bytes.as_ref(),
                            preferred,
                            remote_addr,
                        );
                    } else if let Some(cmd) = ingress.handle_binary(bytes.to_vec())
                        && let Err(err) = streams.execute(cmd).await
                    {
                        tracing::warn!(session_id, error = %err, "binary runtime command failed");
                    }
                }
                Ok(Message::Close(_)) => break,
                Ok(Message::Ping(_) | Message::Pong(_)) => {}
                Err(err) => {
                    tracing::debug!(session_id, error = %err, "websocket receive error");
                    break;
                }
            }
        }
    });

    tokio::select! {
        _ = &mut write_task => {
            read_task.abort();
        }
        _ = &mut read_task => {
            write_task.abort();
        }
    }

    drop(guard);
    tracing::info!(session_id, ?remote_addr, "websocket client disconnected");
}
