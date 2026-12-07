pub mod assets;
pub mod config;
pub mod decoder;
pub mod hub;
pub mod ingest;
pub mod socket_bridge;
pub mod stream_manager;
pub mod ws;
pub mod zenoh_bridge;

use std::future::IntoFuture as _;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::extract::ws::WebSocketUpgrade;
use axum::extract::ws::rejection::WebSocketUpgradeRejection;
use axum::extract::{ConnectInfo, Query, State};
use axum::http::{HeaderMap, Uri};
use axum::response::{IntoResponse, Json};
use axum::routing::get;
use tokio::net::TcpListener;
use tower_http::trace::TraceLayer;

use crate::assets::serve_embedded_asset;
use crate::config::DEFAULT_MAX_QUEUE;
use crate::decoder::DecoderRegistry;
use crate::hub::Hub;
use crate::stream_manager::StreamManager;
use crate::ws::{WsQuery, ws_handler};

const GRACEFUL_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Clone)]
pub struct AppState {
    pub hub: Arc<Hub>,
    pub decoder: Arc<DecoderRegistry>,
    pub streams: Arc<StreamManager>,
}

fn build_router(state: AppState) -> Router {
    Router::new()
        .route("/ws", get(ws_handler))
        .route("/healthz", get(healthz_handler))
        .route("/", get(root_handler))
        .fallback(get(fallback_asset_handler))
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

async fn healthz_handler(State(state): State<AppState>) -> impl IntoResponse {
    Json(state.hub.health_snapshot())
}

async fn root_handler(
    ws: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
    ConnectInfo(remote_addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Query(query): Query<WsQuery>,
    State(state): State<AppState>,
) -> impl IntoResponse {
    if let Ok(upgrade) = ws {
        return ws_handler(
            upgrade,
            ConnectInfo(remote_addr),
            headers,
            Query(query),
            State(state),
        )
        .await
        .into_response();
    }
    serve_embedded_asset("index.html")
}

async fn fallback_asset_handler(uri: Uri) -> impl IntoResponse {
    serve_embedded_asset(uri.path())
}

pub async fn run_with_listener<F>(
    listener: TcpListener,
    start_default_zenoh: bool,
    shutdown: F,
) -> std::io::Result<()>
where
    F: std::future::Future<Output = ()> + Send + 'static,
{
    let hub = Arc::new(Hub::new(DEFAULT_MAX_QUEUE));
    serve_with_hub(listener, hub, start_default_zenoh, shutdown).await
}

pub async fn run_with_hub<F>(
    listener: TcpListener,
    hub: Arc<Hub>,
    shutdown: F,
) -> std::io::Result<()>
where
    F: std::future::Future<Output = ()> + Send + 'static,
{
    serve_with_hub(listener, hub, false, shutdown).await
}

async fn serve_with_hub<F>(
    listener: TcpListener,
    hub: Arc<Hub>,
    start_default_zenoh: bool,
    shutdown: F,
) -> std::io::Result<()>
where
    F: std::future::Future<Output = ()> + Send + 'static,
{
    let ws_endpoint = listener
        .local_addr()
        .map(|addr| format!("ws://{addr}/ws"))
        .unwrap_or_else(|_| "ws://0.0.0.0:1234/ws".to_string());
    let decoder = Arc::new(DecoderRegistry::new());
    let streams = StreamManager::new(Arc::clone(&hub), Arc::clone(&decoder), ws_endpoint);
    if start_default_zenoh {
        streams.start_default_zenoh().await;
    }

    let (stop_tx, mut stop_rx) = tokio::sync::watch::channel(false);
    let hub_for_signal = Arc::clone(&hub);
    let signal_task = tokio::spawn(async move {
        shutdown.await;
        hub_for_signal.shutdown();
        let _ = stop_tx.send(true);
    });

    let app = build_router(AppState {
        hub: Arc::clone(&hub),
        decoder,
        streams: Arc::clone(&streams),
    });

    let mut serve_stop_rx = stop_rx.clone();
    let mut serve_fut = std::pin::pin!(
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .with_graceful_shutdown(async move {
            let _ = serve_stop_rx.wait_for(|&stopped| stopped).await;
        })
        .into_future()
    );

    let result = tokio::select! {
        res = &mut serve_fut => res,
        _ = stop_rx.wait_for(|&stopped| stopped) => {
            match tokio::time::timeout(GRACEFUL_SHUTDOWN_TIMEOUT, &mut serve_fut).await {
                Ok(res) => res,
                Err(_) => {
                    tracing::warn!("timed out draining open HTTP/WebSocket connections; forcing server close");
                    Ok(())
                }
            }
        }
    };

    signal_task.abort();
    hub.shutdown();
    if tokio::time::timeout(GRACEFUL_SHUTDOWN_TIMEOUT, streams.shutdown_all())
        .await
        .is_err()
    {
        tracing::warn!("timed out waiting for background streams to stop");
    }
    result
}
