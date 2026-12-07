use std::sync::{Arc, RwLock};
use std::time::Duration;

use awakelion_protocol::{
    ControlCommand, DEFAULT_HOST_PREFIX, LogTimestamp, PayloadEncoding, StreamStateKind,
    TransportKind, default_zenoh_key_for_prefix, normalize_host_prefix,
};
use tokio::sync::{broadcast, oneshot, watch};
use tokio::task::JoinHandle;
use zenoh::bytes::Encoding;
use zenoh::sample::{Sample, SampleKind};

use crate::decoder::DecoderRegistry;
use crate::hub::{Hub, wait_for_shutdown};
use crate::ingest::{
    RawInbound, StatusCallback, StreamIngestor, StreamIngestorConfig, StreamMetrics,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZenohBridgeConfig {
    pub connect_endpoints: Vec<String>,
    pub listen_endpoints: Vec<String>,
    pub key_expr: String,
    pub control_prefix: String,
    pub enable_multicast_scouting: bool,
}

impl Default for ZenohBridgeConfig {
    fn default() -> Self {
        Self {
            connect_endpoints: Vec::new(),
            listen_endpoints: Vec::new(),
            key_expr: default_zenoh_key_for_prefix(DEFAULT_HOST_PREFIX),
            control_prefix: DEFAULT_HOST_PREFIX.to_string(),
            enable_multicast_scouting: true,
        }
    }
}

pub struct ZenohBridgeHandle {
    pub stop_tx: watch::Sender<bool>,
    task: JoinHandle<()>,
}

impl ZenohBridgeHandle {
    pub async fn stop_and_join(self) {
        let _ = self.stop_tx.send(true);
        let _ = self.task.await;
    }

    pub async fn join(self) {
        let _ = self.task.await;
    }
}

pub fn derive_control_prefix(key_expr: &str, host_prefix: &str) -> String {
    let normalized_host = normalize_host_prefix(host_prefix);
    if !normalized_host.is_empty() {
        return normalized_host;
    }
    let first = key_expr
        .trim_matches('/')
        .split('/')
        .next()
        .unwrap_or_default();
    if first.is_empty() || first.contains('*') || first.contains('$') {
        DEFAULT_HOST_PREFIX.to_string()
    } else {
        first.to_string()
    }
}

fn sample_timestamp(sample: &Sample) -> Option<LogTimestamp> {
    let ts = sample.timestamp()?;
    let secs = ts.get_time().as_secs();
    let subsec_nanos = ts.get_time().subsec_nanos();
    let millis = (secs as i64)
        .saturating_mul(1000)
        .saturating_add((subsec_nanos / 1_000_000) as i64);
    Some(LogTimestamp::Integer(millis))
}

fn is_control_key_expr(key_expr: &str, control_prefix: &str) -> bool {
    let trimmed = key_expr.trim_matches('/');
    let prefix = control_prefix.trim_matches('/');
    if prefix.is_empty() {
        return trimmed == "control" || trimmed.ends_with("/control");
    }
    trimmed == format!("{prefix}/control")
        || (trimmed.starts_with(&format!("{prefix}/")) && trimmed.ends_with("/control"))
}

fn build_zenoh_config(
    cfg: &ZenohBridgeConfig,
    multicast_override: Option<bool>,
) -> Result<(zenoh::Config, bool), String> {
    let from_env = std::env::var_os("ZENOH_CONFIG").is_some();
    let mut zconfig = if from_env {
        zenoh::Config::from_env().map_err(|e| format!("failed to load ZENOH_CONFIG: {e}"))?
    } else {
        let mut default_cfg = zenoh::Config::default();
        default_cfg
            .insert_json5("mode", "\"peer\"")
            .map_err(|e| format!("failed to set zenoh mode: {e}"))?;
        default_cfg
    };

    if !from_env || multicast_override.is_some() {
        let enable_multicast = multicast_override.unwrap_or(cfg.enable_multicast_scouting);
        let multicast_json = if enable_multicast { "true" } else { "false" };
        zconfig
            .insert_json5("scouting/multicast/enabled", multicast_json)
            .map_err(|e| format!("failed to configure zenoh multicast scouting: {e}"))?;
    }

    if !cfg.connect_endpoints.is_empty() {
        let json = serde_json::to_string(&cfg.connect_endpoints)
            .map_err(|e| format!("failed to serialize zenoh connect endpoints: {e}"))?;
        zconfig
            .insert_json5("connect/endpoints", &json)
            .map_err(|e| format!("failed to configure zenoh connect endpoints: {e}"))?;
    }

    if !cfg.listen_endpoints.is_empty() {
        let json = serde_json::to_string(&cfg.listen_endpoints)
            .map_err(|e| format!("failed to serialize zenoh listen endpoints: {e}"))?;
        zconfig
            .insert_json5("listen/endpoints", &json)
            .map_err(|e| format!("failed to configure zenoh listen endpoints: {e}"))?;
    }

    Ok((zconfig, from_env))
}

/// Spawns a non-blocking Zenoh bridge task with optional multicast-disabled fallback.
pub fn spawn_zenoh_bridge(
    hub: Arc<Hub>,
    decoder: Arc<DecoderRegistry>,
    host_prefix: Arc<RwLock<String>>,
    config: ZenohBridgeConfig,
    metrics: Arc<StreamMetrics>,
    on_status_change: Option<StatusCallback>,
) -> Result<ZenohBridgeHandle, String> {
    let (handle, _ready_rx) =
        spawn_zenoh_bridge_internal(hub, decoder, host_prefix, config, metrics, on_status_change)?;
    Ok(handle)
}

/// Starts a Zenoh bridge and waits until its subscriber is declared (for deterministic tests).
pub async fn start_zenoh_bridge(
    hub: Arc<Hub>,
    decoder: Arc<DecoderRegistry>,
    host_prefix: Arc<RwLock<String>>,
    config: ZenohBridgeConfig,
) -> Result<ZenohBridgeHandle, String> {
    let metrics = Arc::new(StreamMetrics::new(
        StreamStateKind::Starting,
        config.key_expr.clone(),
    ));
    let (handle, ready_rx) =
        spawn_zenoh_bridge_internal(hub, decoder, host_prefix, config, metrics, None)?;
    match ready_rx.await {
        Ok(Ok(())) => Ok(handle),
        Ok(Err(err)) => {
            handle.stop_and_join().await;
            Err(err)
        }
        Err(_) => {
            handle.stop_and_join().await;
            Err("zenoh bridge stopped before becoming ready".to_string())
        }
    }
}

fn spawn_zenoh_bridge_internal(
    hub: Arc<Hub>,
    decoder: Arc<DecoderRegistry>,
    host_prefix: Arc<RwLock<String>>,
    config: ZenohBridgeConfig,
    metrics: Arc<StreamMetrics>,
    on_status_change: Option<StatusCallback>,
) -> Result<(ZenohBridgeHandle, oneshot::Receiver<Result<(), String>>), String> {
    let key_expr = config.key_expr.trim().to_string();
    if key_expr.is_empty() {
        return Err("zenoh key expression must not be empty".to_string());
    }
    let (primary_zconfig, from_env) = build_zenoh_config(&config, None)?;
    let fallback_zconfig = if !from_env && config.enable_multicast_scouting {
        build_zenoh_config(&config, Some(false))
            .ok()
            .map(|(c, _)| c)
    } else {
        None
    };

    let (stop_tx, mut stop_rx) = watch::channel(false);
    let (ready_tx, ready_rx) = oneshot::channel();
    let mut shutdown_rx = hub.subscribe_shutdown();
    let mut control_rx = hub.subscribe_control();
    let fallback_control_prefix = config.control_prefix.trim_matches('/').to_string();
    let connect_endpoints = config.connect_endpoints.clone();
    let listen_endpoints = config.listen_endpoints.clone();

    let notify_cb = on_status_change.clone();
    let notify = move || {
        if let Some(ref cb) = notify_cb {
            cb();
        }
    };

    let task = tokio::spawn(async move {
        let mut ready_tx = Some(ready_tx);
        let open_result = tokio::select! {
            biased;
            stopped = wait_for_shutdown(&mut shutdown_rx) => {
                if stopped {
                    metrics.set_state(StreamStateKind::Stopped, None);
                    notify();
                    return;
                }
                Err("shutdown interrupted".to_string())
            }
            stopped = wait_for_shutdown(&mut stop_rx) => {
                if stopped {
                    metrics.set_state(StreamStateKind::Stopped, None);
                    notify();
                    return;
                }
                Err("stopped".to_string())
            }
            res = open_zenoh_with_fallback(primary_zconfig, fallback_zconfig) => res,
        };

        let session = match open_result {
            Ok(session) => session,
            Err(err) => {
                tracing::error!(error = %err, "zenoh bridge degraded: failed to open session");
                metrics.set_state(StreamStateKind::Error, Some(err.clone()));
                if let Some(tx) = ready_tx.take() {
                    let _ = tx.send(Err(err));
                }
                notify();
                return;
            }
        };

        let subscriber = match session.declare_subscriber(&key_expr).await {
            Ok(sub) => sub,
            Err(err) => {
                let msg = format!("failed to declare zenoh subscriber for '{key_expr}': {err}");
                tracing::error!(error = %msg, "zenoh bridge degraded");
                metrics.set_state(StreamStateKind::Error, Some(msg.clone()));
                let _ = session.close().await;
                if let Some(tx) = ready_tx.take() {
                    let _ = tx.send(Err(msg));
                }
                notify();
                return;
            }
        };

        metrics.set_state(StreamStateKind::Active, None);
        if let Some(tx) = ready_tx.take() {
            let _ = tx.send(Ok(()));
        }
        notify();

        tracing::info!(
            key_expr = %key_expr,
            connect = ?connect_endpoints,
            listen = ?listen_endpoints,
            "zenoh bridge active"
        );

        let mut ingestor = StreamIngestor::new(StreamIngestorConfig {
            hub,
            stream_id: "zenoh".to_string(),
            transport: TransportKind::Zenoh,
            decoder,
            global_host_prefix: Arc::clone(&host_prefix),
            prefix_override: None,
            metrics: Arc::clone(&metrics),
            on_status_change: on_status_change.clone(),
        });

        loop {
            tokio::select! {
                biased;
                stopped = wait_for_shutdown(&mut shutdown_rx) => {
                    if stopped {
                        break;
                    }
                }
                stopped = wait_for_shutdown(&mut stop_rx) => {
                    if stopped {
                        break;
                    }
                }
                recv = subscriber.recv_async() => {
                    let Ok(sample) = recv else {
                        break;
                    };
                    if sample.kind() == SampleKind::Delete {
                        continue;
                    }
                    let key_str = sample.key_expr().as_str();
                    let live_prefix = host_prefix.read().expect("host prefix lock").clone();
                    let live_control_prefix =
                        effective_control_prefix(&key_expr, &live_prefix, &fallback_control_prefix);
                    if is_control_key_expr(key_str, &live_control_prefix) {
                        continue;
                    }

                    let payload_bytes = sample.payload().to_bytes();
                    let encoding = sample.encoding().to_string();
                    let attachment_cow = sample.attachment().map(|a| a.to_bytes());
                    let ts = sample_timestamp(&sample);

                    ingestor.ingest_raw(RawInbound {
                        topic: key_str,
                        payload: payload_bytes.as_ref(),
                        raw_byte_len: payload_bytes.len(),
                        encoding_hint: &encoding,
                        preferred: PayloadEncoding::Auto,
                        attachment: attachment_cow.as_deref(),
                        peer_addr: None,
                        transport_timestamp: ts,
                    });
                }
                ctrl = control_rx.recv() => {
                    match ctrl {
                        Ok(cmd) => {
                            let live_prefix = host_prefix.read().expect("host prefix lock").clone();
                            let live_control_prefix = effective_control_prefix(
                                &key_expr,
                                &live_prefix,
                                &fallback_control_prefix,
                            );
                            publish_zenoh_control(&session, &live_control_prefix, &ingestor, &cmd).await;
                        }
                        Err(broadcast::error::RecvError::Lagged(skipped)) => {
                            tracing::warn!(skipped, "zenoh bridge lagged behind control broadcast");
                        }
                        Err(broadcast::error::RecvError::Closed) => break,
                    }
                }
            }
        }

        drop(ingestor);
        let _ = tokio::time::timeout(Duration::from_secs(2), subscriber.undeclare()).await;
        let _ = tokio::time::timeout(Duration::from_secs(2), session.close()).await;
        metrics.set_state(StreamStateKind::Stopped, None);
        notify();
        tracing::info!("zenoh bridge stopped");
    });

    Ok((ZenohBridgeHandle { stop_tx, task }, ready_rx))
}

async fn open_zenoh_with_fallback(
    primary: zenoh::Config,
    fallback: Option<zenoh::Config>,
) -> Result<zenoh::Session, String> {
    match zenoh::open(primary).await {
        Ok(session) => Ok(session),
        Err(primary_err) => {
            if let Some(retry_cfg) = fallback {
                tracing::warn!(
                    error = %primary_err,
                    "zenoh open with multicast scouting failed; retrying without multicast"
                );
                zenoh::open(retry_cfg)
                    .await
                    .map_err(|retry_err| format!("failed to open zenoh session: {retry_err}"))
            } else {
                Err(format!("failed to open zenoh session: {primary_err}"))
            }
        }
    }
}

async fn publish_zenoh_control(
    session: &zenoh::Session,
    control_prefix: &str,
    ingestor: &StreamIngestor,
    cmd: &ControlCommand,
) {
    let payload = match serde_json::to_string(cmd) {
        Ok(json) => json,
        Err(err) => {
            tracing::error!(error = %err, "failed to serialize zenoh control command");
            return;
        }
    };

    let targets: Vec<String> = match &cmd.target {
        Some(target) => {
            let normalized = target.strip_prefix("zenoh:").unwrap_or(target);
            if ingestor.contains_host(normalized) {
                vec![control_key(control_prefix, Some(normalized))]
            } else {
                return;
            }
        }
        None => {
            let mut keys = vec![control_key(control_prefix, None)];
            for host in ingestor.hosts() {
                keys.push(control_key(control_prefix, Some(host)));
            }
            keys
        }
    };

    for key in targets {
        if let Err(err) = session
            .put(&key, payload.as_bytes())
            .encoding(Encoding::APPLICATION_JSON)
            .await
        {
            tracing::warn!(key = %key, error = %err, "failed to publish zenoh control command");
        }
    }
}

fn effective_control_prefix(key_expr: &str, live_prefix: &str, fallback: &str) -> String {
    let normalized_live = normalize_host_prefix(live_prefix);
    if !normalized_live.is_empty() {
        return normalized_live;
    }
    if !fallback.is_empty() {
        return fallback.to_string();
    }
    derive_control_prefix(key_expr, live_prefix)
}

fn control_key(control_prefix: &str, host: Option<&str>) -> String {
    let prefix = control_prefix.trim_matches('/');
    match (prefix.is_empty(), host) {
        (true, Some(h)) => format!("{h}/control"),
        (true, None) => "control".to_string(),
        (false, Some(h)) => format!("{prefix}/{h}/control"),
        (false, None) => format!("{prefix}/control"),
    }
}
