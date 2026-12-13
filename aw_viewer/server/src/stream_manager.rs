use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock, Weak};

use awakelion_protocol::{
    PayloadEncoding, RuntimeCommand, RuntimeStateSnapshot, SchemaKind, SocketStreamConfig,
    StreamStateKind, StreamStatus, TransportKind, ZenohStreamConfig, default_zenoh_key_for_prefix,
    normalize_host_prefix,
};
use tokio::sync::Mutex;

use crate::decoder::DecoderRegistry;
use crate::hub::{Hub, trim_non_empty};
use crate::ingest::{StatusCallback, StreamMetrics};
use crate::socket_bridge::{RunningSocketStream, SocketStreamRuntime, start_socket_stream};
use crate::zenoh_bridge::{
    ZenohBridgeConfig, ZenohBridgeHandle, derive_control_prefix, spawn_zenoh_bridge,
};

struct ManagedZenoh {
    handle: ZenohBridgeHandle,
    uses_auto_key: bool,
}

struct ManagedSocket {
    config: SocketStreamConfig,
    metrics: Arc<StreamMetrics>,
    running: Option<RunningSocketStream>,
}

struct SocketRegistry {
    streams: Mutex<BTreeMap<String, ManagedSocket>>,
    snapshots: RwLock<BTreeMap<String, (SocketStreamConfig, Arc<StreamMetrics>)>>,
}

impl SocketRegistry {
    fn new() -> Self {
        Self {
            streams: Mutex::new(BTreeMap::new()),
            snapshots: RwLock::new(BTreeMap::new()),
        }
    }

    fn snapshot_statuses(&self) -> Vec<StreamStatus> {
        self.snapshots
            .read()
            .expect("socket snapshots lock")
            .iter()
            .map(|(id, (cfg, metrics))| {
                let (state, endpoint, rx_packets, rx_bytes, error) = metrics.snapshot();
                StreamStatus {
                    id: id.clone(),
                    transport: cfg.kind.as_transport(),
                    state,
                    endpoint,
                    encoding: cfg.encoding,
                    framing: Some(cfg.framing),
                    default_topic: cfg.default_topic.clone(),
                    host_prefix: cfg.host_prefix.clone(),
                    rx_packets,
                    rx_bytes,
                    error,
                }
            })
            .collect()
    }

    async fn upsert_running(
        &self,
        id: String,
        mut cfg: SocketStreamConfig,
        runtime_factory: impl FnOnce(Arc<StreamMetrics>) -> SocketStreamRuntime,
    ) -> Result<(), String> {
        let mut map = self.streams.lock().await;
        if let Some(existing) = map.get_mut(&id)
            && let Some(old_running) = existing.running.take()
        {
            old_running.stop_and_join().await;
        }

        let metrics = Arc::new(StreamMetrics::new(
            StreamStateKind::Starting,
            cfg.bind_addr.clone(),
        ));
        let running = start_socket_stream(
            id.clone(),
            cfg.clone(),
            runtime_factory(Arc::clone(&metrics)),
        )
        .await?;
        cfg.bind_addr = running.bound_addr.to_string();

        map.insert(
            id.clone(),
            ManagedSocket {
                config: cfg.clone(),
                metrics: Arc::clone(&metrics),
                running: Some(running),
            },
        );
        self.snapshots
            .write()
            .expect("socket snapshots lock")
            .insert(id, (cfg, metrics));
        Ok(())
    }

    async fn set_enabled(
        &self,
        id: &str,
        enabled: bool,
        runtime_factory: impl FnOnce(Arc<StreamMetrics>) -> SocketStreamRuntime,
    ) -> Result<(), String> {
        let mut map = self.streams.lock().await;
        let Some(managed) = map.get_mut(id) else {
            return Err(format!("stream '{id}' not found"));
        };

        if !enabled {
            if let Some(running) = managed.running.take() {
                running.stop_and_join().await;
            }
            managed.metrics.set_state(StreamStateKind::Stopped, None);
            return Ok(());
        }

        if managed.running.is_some() {
            return Ok(());
        }

        managed.metrics.set_state(StreamStateKind::Starting, None);
        let running = match start_socket_stream(
            id.to_string(),
            managed.config.clone(),
            runtime_factory(Arc::clone(&managed.metrics)),
        )
        .await
        {
            Ok(running) => running,
            Err(err) => {
                managed
                    .metrics
                    .set_state(StreamStateKind::Error, Some(err.clone()));
                return Err(err);
            }
        };
        managed.config.bind_addr = running.bound_addr.to_string();
        managed.running = Some(running);
        self.snapshots
            .write()
            .expect("socket snapshots lock")
            .insert(
                id.to_string(),
                (managed.config.clone(), Arc::clone(&managed.metrics)),
            );
        Ok(())
    }

    async fn remove(&self, id: &str) -> Result<(), String> {
        let removed = {
            let mut map = self.streams.lock().await;
            let entry = map.remove(id);
            self.snapshots
                .write()
                .expect("socket snapshots lock")
                .remove(id);
            entry
        };
        match removed {
            Some(managed) => {
                if let Some(running) = managed.running {
                    running.stop_and_join().await;
                }
                Ok(())
            }
            None => Err(format!("stream '{id}' not found")),
        }
    }

    async fn shutdown_all(&self) {
        let drained: Vec<ManagedSocket> = {
            let mut map = self.streams.lock().await;
            let keys: Vec<String> = map.keys().cloned().collect();
            let list = keys.into_iter().filter_map(|k| map.remove(&k)).collect();
            self.snapshots
                .write()
                .expect("socket snapshots lock")
                .clear();
            list
        };
        for socket in drained {
            if let Some(running) = socket.running {
                running.stop_and_join().await;
            }
        }
    }
}

pub struct StreamManager {
    hub: Arc<Hub>,
    decoder: Arc<DecoderRegistry>,
    host_prefix: Arc<RwLock<String>>,
    ws_endpoint: String,
    last_error: RwLock<Option<String>>,
    zenoh_config: RwLock<ZenohStreamConfig>,
    zenoh_runtime: Mutex<Option<ManagedZenoh>>,
    zenoh_metrics: RwLock<Arc<StreamMetrics>>,
    sockets: SocketRegistry,
    next_stream_seq: AtomicU64,
}

impl StreamManager {
    pub fn new(hub: Arc<Hub>, decoder: Arc<DecoderRegistry>, ws_endpoint: String) -> Arc<Self> {
        let host_prefix = hub.host_prefix_arc();
        let initial_prefix = host_prefix.read().expect("host prefix lock").clone();
        let initial_key = default_zenoh_key_for_prefix(&initial_prefix);
        Arc::new(Self {
            hub,
            decoder,
            host_prefix,
            ws_endpoint,
            last_error: RwLock::new(None),
            zenoh_config: RwLock::new(ZenohStreamConfig {
                enabled: false,
                ..ZenohStreamConfig::default()
            }),
            zenoh_runtime: Mutex::new(None),
            zenoh_metrics: RwLock::new(Arc::new(StreamMetrics::new(
                StreamStateKind::Stopped,
                initial_key,
            ))),
            sockets: SocketRegistry::new(),
            next_stream_seq: AtomicU64::new(1),
        })
    }

    fn broadcast_snapshot(&self) {
        let snap = self.snapshot();
        self.hub.broadcast_runtime_config(&snap);
    }

    fn make_notify_callback(self: &Arc<Self>) -> StatusCallback {
        let weak_self: Weak<Self> = Arc::downgrade(self);
        Arc::new(move || {
            if let Some(mgr) = weak_self.upgrade() {
                mgr.broadcast_snapshot();
            }
        })
    }

    /// Starts the default resident Zenoh stream in the background without blocking HTTP startup.
    pub async fn start_default_zenoh(self: &Arc<Self>) {
        if let Err(err) = self.apply_zenoh_config(ZenohStreamConfig::default()).await {
            tracing::warn!(error = %err, "failed to start default zenoh stream");
        }
    }

    pub fn snapshot(&self) -> RuntimeStateSnapshot {
        let host_prefix = self.host_prefix.read().expect("host prefix lock").clone();
        let zenoh_cfg = self.zenoh_config.read().expect("zenoh config lock").clone();
        let mut streams = Vec::new();

        streams.push(StreamStatus {
            id: "ws-builtin".to_string(),
            transport: TransportKind::WebSocket,
            state: StreamStateKind::Active,
            endpoint: self.ws_endpoint.clone(),
            encoding: PayloadEncoding::Auto,
            framing: None,
            default_topic: None,
            host_prefix: Some(host_prefix.clone()),
            rx_packets: 0,
            rx_bytes: 0,
            error: None,
        });

        let (z_state, z_endpoint, z_packets, z_bytes, z_error) = self
            .zenoh_metrics
            .read()
            .expect("zenoh metrics lock")
            .snapshot();
        let effective_key = resolve_zenoh_key(&zenoh_cfg, &host_prefix);
        streams.push(StreamStatus {
            id: "zenoh".to_string(),
            transport: TransportKind::Zenoh,
            state: z_state,
            endpoint: z_endpoint,
            encoding: PayloadEncoding::Auto,
            framing: None,
            default_topic: Some(effective_key),
            host_prefix: Some(host_prefix.clone()),
            rx_packets: z_packets,
            rx_bytes: z_bytes,
            error: z_error,
        });

        streams.extend(self.sockets.snapshot_statuses());

        RuntimeStateSnapshot {
            host_prefix,
            zenoh: zenoh_cfg,
            streams,
            protobuf: self.decoder.snapshot(SchemaKind::Protobuf),
            flatbuffers: self.decoder.snapshot(SchemaKind::FlatBuffers),
            last_error: self.last_error.read().expect("last error lock").clone(),
        }
    }

    pub async fn execute(
        self: &Arc<Self>,
        cmd: RuntimeCommand,
    ) -> Result<RuntimeStateSnapshot, String> {
        let result = match cmd {
            RuntimeCommand::SetHostPrefix { host_prefix } => {
                tracing::info!(host_prefix = %host_prefix, "updating host prefix");
                self.apply_host_prefix(&host_prefix).await
            }
            RuntimeCommand::ConfigureZenoh(cfg) => {
                tracing::info!(
                    enabled = cfg.enabled,
                    connect = ?cfg.connect_endpoints,
                    key_expr = ?cfg.key_expr,
                    "updating zenoh bridge configuration"
                );
                self.apply_zenoh_config(cfg).await
            }
            RuntimeCommand::AddSocketStream(cfg) => {
                tracing::info!(
                    kind = ?cfg.kind,
                    bind_addr = %cfg.bind_addr,
                    encoding = ?cfg.encoding,
                    "starting socket stream"
                );
                self.add_socket_stream(cfg).await
            }
            RuntimeCommand::SetStreamEnabled { id, enabled } => {
                tracing::info!(stream_id = %id, enabled, "toggling stream state");
                self.set_stream_enabled(&id, enabled).await
            }
            RuntimeCommand::RemoveStream { id } => {
                tracing::info!(stream_id = %id, "removing stream");
                self.remove_stream(&id).await
            }
            RuntimeCommand::UpsertSchemaFiles {
                kind,
                files,
                replace,
            } => {
                let file_count = files.len();
                let res = self.decoder.upsert_schema_files(kind, files, replace);
                if let Ok(ref snap) = res {
                    tracing::info!(
                        schema_kind = kind.as_str(),
                        files = file_count,
                        message_types = snap.message_types.len(),
                        "compiled schemas"
                    );
                }
                res.map(|_| ())
            }
            RuntimeCommand::RemoveSchemaFile { kind, name } => {
                tracing::info!(
                    schema_kind = kind.as_str(),
                    file = %name,
                    "removing schema file"
                );
                self.decoder.remove_schema_file(kind, &name).map(|_| ())
            }
            RuntimeCommand::ConfigureSchemaBindings {
                kind,
                default_message_type,
                bindings,
                use_embedded_timestamp,
                timestamp_field,
            } => {
                tracing::info!(
                    schema_kind = kind.as_str(),
                    default_message_type = ?default_message_type,
                    binding_count = bindings.len(),
                    "updated schema topic bindings"
                );
                self.decoder
                    .configure_bindings(
                        kind,
                        default_message_type,
                        bindings,
                        use_embedded_timestamp,
                        timestamp_field,
                    )
                    .map(|_| ())
            }
        };

        *self.last_error.write().expect("last error lock") = result.as_ref().err().cloned();
        let snap = self.snapshot();
        self.hub.broadcast_runtime_config(&snap);
        result.map(|()| snap)
    }

    pub async fn shutdown_all(&self) {
        if let Some(managed) = self.zenoh_runtime.lock().await.take() {
            managed.handle.stop_and_join().await;
        }
        self.sockets.shutdown_all().await;
    }

    async fn apply_host_prefix(self: &Arc<Self>, raw_prefix: &str) -> Result<(), String> {
        self.hub.set_host_prefix(raw_prefix);

        let should_restart_zenoh = self
            .zenoh_runtime
            .lock()
            .await
            .as_ref()
            .is_some_and(|m| m.uses_auto_key);
        if should_restart_zenoh {
            let current_cfg = self.zenoh_config.read().expect("zenoh config lock").clone();
            if current_cfg.enabled {
                self.apply_zenoh_config(current_cfg).await?;
            }
        }
        Ok(())
    }

    async fn apply_zenoh_config(
        self: &Arc<Self>,
        mut cfg: ZenohStreamConfig,
    ) -> Result<(), String> {
        cfg.connect_endpoints = cfg
            .connect_endpoints
            .into_iter()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        cfg.key_expr = trim_non_empty(cfg.key_expr);

        let mut runtime_guard = self.zenoh_runtime.lock().await;
        if let Some(prev) = runtime_guard.take() {
            prev.handle.stop_and_join().await;
        }

        let host_prefix = self.host_prefix.read().expect("host prefix lock").clone();
        let uses_auto_key = cfg.key_expr.is_none();
        let effective_key = resolve_zenoh_key(&cfg, &host_prefix);
        let control_prefix = derive_control_prefix(&effective_key, &host_prefix);

        *self.zenoh_config.write().expect("zenoh config lock") = cfg.clone();

        if !cfg.enabled {
            *self.zenoh_metrics.write().expect("zenoh metrics lock") =
                Arc::new(StreamMetrics::new(StreamStateKind::Stopped, effective_key));
            return Ok(());
        }

        let endpoint_display = if cfg.connect_endpoints.is_empty() {
            format!("peer ({effective_key})")
        } else {
            format!("{} ({effective_key})", cfg.connect_endpoints.join(", "))
        };
        let metrics = Arc::new(StreamMetrics::new(
            StreamStateKind::Starting,
            endpoint_display,
        ));
        *self.zenoh_metrics.write().expect("zenoh metrics lock") = Arc::clone(&metrics);

        let notify = self.make_notify_callback();
        let bridge_cfg = ZenohBridgeConfig {
            connect_endpoints: cfg.connect_endpoints,
            listen_endpoints: Vec::new(),
            key_expr: effective_key,
            control_prefix,
            enable_multicast_scouting: cfg.enable_multicast_scouting,
        };

        let handle = match spawn_zenoh_bridge(
            Arc::clone(&self.hub),
            Arc::clone(&self.decoder),
            Arc::clone(&self.host_prefix),
            bridge_cfg,
            Arc::clone(&metrics),
            Some(notify),
        ) {
            Ok(handle) => handle,
            Err(err) => {
                metrics.set_state(StreamStateKind::Error, Some(err.clone()));
                return Err(err);
            }
        };

        *runtime_guard = Some(ManagedZenoh {
            handle,
            uses_auto_key,
        });
        Ok(())
    }

    fn socket_runtime(self: &Arc<Self>, metrics: Arc<StreamMetrics>) -> SocketStreamRuntime {
        SocketStreamRuntime {
            hub: Arc::clone(&self.hub),
            decoder: Arc::clone(&self.decoder),
            global_host_prefix: Arc::clone(&self.host_prefix),
            metrics,
            on_status_change: Some(self.make_notify_callback()),
        }
    }

    async fn add_socket_stream(
        self: &Arc<Self>,
        mut cfg: SocketStreamConfig,
    ) -> Result<(), String> {
        let id = trim_non_empty(cfg.id.take()).unwrap_or_else(|| {
            let seq = self.next_stream_seq.fetch_add(1, Ordering::Relaxed);
            format!("{}-{seq}", cfg.kind.as_transport().as_str())
        });

        if id == "ws-builtin" || id == "zenoh" {
            return Err(format!("stream id '{id}' is reserved"));
        }

        cfg.id = Some(id.clone());
        cfg.bind_addr = cfg.bind_addr.trim().to_string();
        cfg.default_topic = trim_non_empty(cfg.default_topic);
        cfg.host_prefix = cfg
            .host_prefix
            .map(|s| normalize_host_prefix(&s))
            .filter(|s| !s.is_empty());

        self.sockets
            .upsert_running(id, cfg, |metrics| self.socket_runtime(metrics))
            .await
    }

    async fn set_stream_enabled(self: &Arc<Self>, id: &str, enabled: bool) -> Result<(), String> {
        let trimmed = id.trim();
        if trimmed == "ws-builtin" {
            return Err("built-in WebSocket listener is always active".to_string());
        }
        if trimmed == "zenoh" {
            let mut cfg = self.zenoh_config.read().expect("zenoh config lock").clone();
            cfg.enabled = enabled;
            return self.apply_zenoh_config(cfg).await;
        }

        self.sockets
            .set_enabled(trimmed, enabled, |metrics| self.socket_runtime(metrics))
            .await
    }

    async fn remove_stream(self: &Arc<Self>, id: &str) -> Result<(), String> {
        let trimmed = id.trim();
        if trimmed == "ws-builtin" {
            return Err("built-in WebSocket listener cannot be removed".to_string());
        }
        if trimmed == "zenoh" {
            let mut cfg = self.zenoh_config.read().expect("zenoh config lock").clone();
            cfg.enabled = false;
            return self.apply_zenoh_config(cfg).await;
        }

        self.sockets.remove(trimmed).await
    }
}

fn resolve_zenoh_key(cfg: &ZenohStreamConfig, host_prefix: &str) -> String {
    cfg.key_expr
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| default_zenoh_key_for_prefix(host_prefix))
}
