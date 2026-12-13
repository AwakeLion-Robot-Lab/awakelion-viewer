use std::collections::BTreeSet;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

use awakelion_protocol::{
    ClientInfo, ClientRole, ControlCommand, DEFAULT_HOST_PREFIX, LogRecord, PayloadFormat,
    RuntimeCommand, RuntimeStateSnapshot, Subscription, TopicSample, TransportKind, WireFrame,
    decode_binary, decode_text, encode_binary, encode_text, extract_hostname_with_prefix,
    normalize_host_prefix, resolve_host_candidate,
};
use dashmap::DashMap;
use serde::Serialize;
use tokio::sync::{broadcast, mpsc, watch};

pub type SessionId = u64;

const CONTROL_BROADCAST_CAPACITY: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutboundFrame {
    Text(String),
    Binary(Vec<u8>),
}

#[derive(Debug, Clone, Serialize)]
pub struct HealthSnapshot {
    pub status: &'static str,
    pub host_prefix: String,
    pub total_sessions: usize,
    pub producers: usize,
    pub viewers: usize,
    pub legacy: usize,
    pub zenoh_sessions: usize,
    pub udp_sessions: usize,
    pub tcp_sessions: usize,
    pub dropped_frames: u64,
}

#[derive(Debug, Clone)]
pub struct SessionOpenParams {
    pub role: ClientRole,
    pub transport: TransportKind,
    pub client_id: Option<String>,
    pub name: Option<String>,
    pub hostname: Option<String>,
    pub remote_addr: Option<SocketAddr>,
}

#[derive(Debug)]
struct SessionMeta {
    client_id: String,
    name: String,
    hostname: Option<String>,
    raw_hostname: Option<String>,
    hostname_explicit: bool,
    transport: TransportKind,
    role: ClientRole,
    topics: BTreeSet<String>,
    formats: BTreeSet<PayloadFormat>,
    subscription: Subscription,
}

#[derive(Debug)]
struct SessionEntry {
    session_id: SessionId,
    remote_addr: Option<String>,
    connected_at_ms: i64,
    meta: RwLock<SessionMeta>,
    tx: mpsc::Sender<OutboundFrame>,
    dropped_frames: AtomicU64,
}

impl SessionEntry {
    fn client_info(&self) -> ClientInfo {
        let meta = self.meta.read().expect("session meta lock");
        ClientInfo {
            client_id: meta.client_id.clone(),
            name: meta.name.clone(),
            hostname: meta.hostname.clone(),
            transport: meta.transport,
            role: meta.role,
            remote_addr: self.remote_addr.clone(),
            connected_at_ms: self.connected_at_ms,
            topics: meta.topics.iter().cloned().collect(),
            formats: meta.formats.iter().copied().collect(),
        }
    }

    fn role(&self) -> ClientRole {
        self.meta.read().expect("session meta lock").role
    }

    fn transport(&self) -> TransportKind {
        self.meta.read().expect("session meta lock").transport
    }

    fn identity_snapshot(&self) -> (ClientRole, String) {
        let meta = self.meta.read().expect("session meta lock");
        (meta.role, meta.client_id.clone())
    }
}

pub struct SessionGuard {
    hub: Arc<Hub>,
    session_id: SessionId,
    initial_client_id: String,
}

impl SessionGuard {
    pub fn session_id(&self) -> SessionId {
        self.session_id
    }

    pub fn client_id(&self) -> &str {
        &self.initial_client_id
    }

    pub fn ingress(&self) -> SessionIngress {
        SessionIngress {
            hub: Arc::clone(&self.hub),
            session_id: self.session_id,
        }
    }
}

impl Drop for SessionGuard {
    fn drop(&mut self) {
        self.hub.unregister(self.session_id);
    }
}

#[derive(Clone)]
pub struct SessionIngress {
    hub: Arc<Hub>,
    session_id: SessionId,
}

impl SessionIngress {
    pub fn handle_text(&self, text: String) -> Option<RuntimeCommand> {
        self.hub
            .handle_incoming(self.session_id, OutboundFrame::Text(text))
    }

    pub fn handle_binary(&self, bytes: Vec<u8>) -> Option<RuntimeCommand> {
        self.hub
            .handle_incoming(self.session_id, OutboundFrame::Binary(bytes))
    }

    pub fn record_format(&self, format: PayloadFormat) {
        self.hub.record_session_format(self.session_id, format);
    }

    pub fn ingest_log(&self, record: LogRecord) {
        self.hub.ingest_parsed_log(self.session_id, record);
    }

    pub fn ingest_topic(&self, sample: TopicSample) {
        self.hub.ingest_parsed_topic(self.session_id, sample);
    }
}

pub struct OpenedSession {
    pub guard: SessionGuard,
    pub outbound_rx: mpsc::Receiver<OutboundFrame>,
    pub shutdown_rx: watch::Receiver<bool>,
}

#[derive(Debug)]
pub struct Hub {
    sessions: DashMap<SessionId, Arc<SessionEntry>>,
    next_id: AtomicU64,
    active_subscribers: AtomicUsize,
    max_queue: usize,
    total_dropped_frames: AtomicU64,
    host_prefix: Arc<RwLock<String>>,
    shutdown_tx: watch::Sender<bool>,
    control_tx: broadcast::Sender<ControlCommand>,
}

impl Hub {
    pub fn new(max_queue: usize) -> Self {
        assert!(max_queue > 0, "Hub max_queue must be greater than zero");
        let (shutdown_tx, _) = watch::channel(false);
        let (control_tx, _) = broadcast::channel(CONTROL_BROADCAST_CAPACITY);
        Self {
            sessions: DashMap::new(),
            next_id: AtomicU64::new(1),
            active_subscribers: AtomicUsize::new(0),
            max_queue,
            total_dropped_frames: AtomicU64::new(0),
            host_prefix: Arc::new(RwLock::new(DEFAULT_HOST_PREFIX.to_string())),
            shutdown_tx,
            control_tx,
        }
    }

    pub fn host_prefix(&self) -> String {
        self.host_prefix.read().expect("host prefix lock").clone()
    }

    pub fn host_prefix_arc(&self) -> Arc<RwLock<String>> {
        Arc::clone(&self.host_prefix)
    }

    pub fn set_host_prefix(&self, raw: &str) -> String {
        let normalized = normalize_host_prefix(raw);
        {
            let mut guard = self.host_prefix.write().expect("host prefix lock");
            *guard = normalized.clone();
        }

        let mut any_changed = false;
        for entry in self.sessions.iter() {
            let session = entry.value();
            if session.role() == ClientRole::Viewer {
                continue;
            }
            let mut meta = session.meta.write().expect("session meta lock");
            let next_host = if let Some(ref raw_host) = meta.raw_hostname {
                Some(resolve_host_candidate(raw_host, &normalized))
            } else if !meta.hostname_explicit {
                meta.topics
                    .iter()
                    .find_map(|topic| extract_hostname_with_prefix(topic, &normalized))
                    .or_else(|| {
                        session
                            .remote_addr
                            .as_deref()
                            .and_then(|addr| addr.parse::<SocketAddr>().ok())
                            .map(|addr| addr.ip().to_string())
                    })
            } else {
                None
            };

            if let Some(host) = next_host
                && meta.hostname.as_deref() != Some(host.as_str())
            {
                meta.hostname = Some(host);
                any_changed = true;
            }
        }

        if any_changed {
            self.broadcast_directory(None);
        }
        normalized
    }

    pub fn shutdown(&self) {
        let _ = self.shutdown_tx.send(true);
    }

    pub fn subscribe_shutdown(&self) -> watch::Receiver<bool> {
        self.shutdown_tx.subscribe()
    }

    pub fn subscribe_control(&self) -> broadcast::Receiver<ControlCommand> {
        self.control_tx.subscribe()
    }

    pub fn open_session(self: &Arc<Self>, params: SessionOpenParams) -> OpenedSession {
        let session_id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let resolved_id =
            trim_non_empty(params.client_id).unwrap_or_else(|| format!("client-{session_id}"));
        let host_prefix = self.host_prefix();
        let raw_hostname = trim_non_empty(params.hostname);
        let explicit_host = raw_hostname
            .as_ref()
            .map(|host| resolve_host_candidate(host, &host_prefix));
        let hostname_explicit = explicit_host.is_some();
        let resolved_hostname =
            explicit_host.or_else(|| params.remote_addr.map(|addr| addr.ip().to_string()));
        let resolved_name = trim_non_empty(params.name).unwrap_or_else(|| resolved_id.clone());

        let (tx, outbound_rx) = mpsc::channel(self.max_queue);
        let connected_at_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        let entry = Arc::new(SessionEntry {
            session_id,
            remote_addr: params.remote_addr.map(|a| a.to_string()),
            connected_at_ms,
            meta: RwLock::new(SessionMeta {
                client_id: resolved_id.clone(),
                name: resolved_name,
                hostname: resolved_hostname,
                raw_hostname,
                hostname_explicit,
                transport: params.transport,
                role: params.role,
                topics: BTreeSet::new(),
                formats: BTreeSet::new(),
                subscription: Subscription::default(),
            }),
            tx,
            dropped_frames: AtomicU64::new(0),
        });

        self.sessions.insert(session_id, Arc::clone(&entry));
        if is_subscriber_role(params.role) {
            self.active_subscribers.fetch_add(1, Ordering::Relaxed);
        }

        if params.role == ClientRole::Viewer {
            self.send_directory_to(&entry);
        } else {
            self.broadcast_directory(None);
        }

        OpenedSession {
            guard: SessionGuard {
                hub: Arc::clone(self),
                session_id,
                initial_client_id: resolved_id,
            },
            outbound_rx,
            shutdown_rx: self.shutdown_tx.subscribe(),
        }
    }

    fn unregister(&self, session_id: SessionId) {
        if let Some((_, removed)) = self.sessions.remove(&session_id) {
            let role = removed.role();
            if is_subscriber_role(role) {
                self.active_subscribers.fetch_sub(1, Ordering::Relaxed);
            }
            if role != ClientRole::Viewer {
                self.broadcast_directory(None);
            }
        }
    }

    pub fn client_directory(&self) -> Vec<ClientInfo> {
        let mut clients: Vec<ClientInfo> = self
            .sessions
            .iter()
            .filter_map(|entry| {
                let info = entry.value().client_info();
                if info.role == ClientRole::Viewer {
                    None
                } else {
                    Some(info)
                }
            })
            .collect();
        clients.sort_by(|a, b| {
            a.display_host()
                .cmp(b.display_host())
                .then_with(|| a.client_id.cmp(&b.client_id))
        });
        clients
    }

    pub fn health_snapshot(&self) -> HealthSnapshot {
        let mut producers = 0;
        let mut viewers = 0;
        let mut legacy = 0;
        let mut zenoh_sessions = 0;
        let mut udp_sessions = 0;
        let mut tcp_sessions = 0;

        for entry in self.sessions.iter() {
            let value = entry.value();
            match value.role() {
                ClientRole::Producer => producers += 1,
                ClientRole::Viewer => viewers += 1,
                ClientRole::Legacy => legacy += 1,
            }
            match value.transport() {
                TransportKind::Zenoh => zenoh_sessions += 1,
                TransportKind::Udp => udp_sessions += 1,
                TransportKind::Tcp => tcp_sessions += 1,
                TransportKind::WebSocket => {}
            }
        }

        HealthSnapshot {
            status: "ok",
            host_prefix: self.host_prefix(),
            total_sessions: producers + viewers + legacy,
            producers,
            viewers,
            legacy,
            zenoh_sessions,
            udp_sessions,
            tcp_sessions,
            dropped_frames: self.total_dropped_frames.load(Ordering::Relaxed),
        }
    }

    pub fn broadcast_runtime_config(&self, state: &RuntimeStateSnapshot) {
        let frame = WireFrame::RuntimeConfig {
            state: Box::new(state.clone()),
        };
        self.dispatch_text_to_viewers(&frame, ViewerTarget::AllExcept(None), "runtime config");
    }

    pub fn send_runtime_config_to(&self, session_id: SessionId, state: &RuntimeStateSnapshot) {
        let Some(target) = self
            .sessions
            .get(&session_id)
            .map(|r| Arc::clone(r.value()))
        else {
            return;
        };
        if target.role() != ClientRole::Viewer {
            return;
        }
        let frame = WireFrame::RuntimeConfig {
            state: Box::new(state.clone()),
        };
        self.dispatch_text_to_viewers(
            &frame,
            ViewerTarget::Only(&target),
            "initial runtime config",
        );
    }

    fn record_session_format(&self, session_id: SessionId, format: PayloadFormat) {
        let Some(entry) = self
            .sessions
            .get(&session_id)
            .map(|r| Arc::clone(r.value()))
        else {
            return;
        };
        if entry
            .meta
            .read()
            .expect("session meta lock")
            .formats
            .contains(&format)
        {
            return;
        }
        let inserted = {
            let mut meta = entry.meta.write().expect("session meta lock");
            meta.formats.insert(format)
        };
        if inserted && entry.role() != ClientRole::Viewer {
            self.broadcast_directory(None);
        }
    }

    fn handle_incoming(
        &self,
        sender_id: SessionId,
        frame: OutboundFrame,
    ) -> Option<RuntimeCommand> {
        let sender_entry = self
            .sessions
            .get(&sender_id)
            .map(|r| Arc::clone(r.value()))?;

        let is_binary = matches!(frame, OutboundFrame::Binary(_));
        let decoded = match &frame {
            OutboundFrame::Text(text) => decode_text(text),
            OutboundFrame::Binary(bytes) => decode_binary(bytes),
        };

        let (sender_role, sender_client_id) = sender_entry.identity_snapshot();

        let wire = match decoded {
            Ok(w) => w,
            Err(err) => {
                if sender_role == ClientRole::Legacy {
                    tracing::debug!(
                        session_id = sender_id,
                        error = %err,
                        "forwarding undecoded frame from legacy client"
                    );
                    self.fanout(sender_id, frame, |meta| meta.role == ClientRole::Legacy);
                } else {
                    tracing::warn!(
                        session_id = sender_id,
                        client_id = %sender_client_id,
                        error = %err,
                        "dropping malformed frame"
                    );
                }
                return None;
            }
        };

        match wire {
            WireFrame::Hello {
                role,
                client_id,
                name,
                hostname,
                topics,
            } => {
                self.handle_hello(&sender_entry, role, client_id, name, hostname, topics);
                None
            }
            WireFrame::Subscribe(subscription) => {
                let mut meta = sender_entry.meta.write().expect("session meta lock");
                meta.subscription = subscription;
                None
            }
            WireFrame::ClientDirectory { .. } | WireFrame::RuntimeConfig { .. } => {
                tracing::debug!(
                    session_id = sender_id,
                    "ignoring client-sent server status frame"
                );
                None
            }
            WireFrame::RuntimeCommand { command } => {
                if sender_role == ClientRole::Viewer {
                    Some(command)
                } else {
                    tracing::warn!(
                        session_id = sender_id,
                        client_id = %sender_client_id,
                        ?sender_role,
                        "rejecting runtime command from non-viewer session"
                    );
                    None
                }
            }
            WireFrame::Log(record) => {
                self.record_session_format(
                    sender_id,
                    if is_binary {
                        PayloadFormat::MsgPack
                    } else {
                        PayloadFormat::Json
                    },
                );
                self.handle_log(&sender_entry, &sender_client_id, record, is_binary);
                None
            }
            WireFrame::Topic(sample) => {
                self.record_session_format(
                    sender_id,
                    if is_binary {
                        PayloadFormat::MsgPack
                    } else {
                        PayloadFormat::Json
                    },
                );
                self.handle_topic(&sender_entry, &sender_client_id, sample, is_binary);
                None
            }
            WireFrame::Control(cmd) => {
                self.handle_control(sender_id, cmd);
                None
            }
        }
    }

    fn ingest_parsed_log(&self, sender_id: SessionId, record: LogRecord) {
        let Some(sender_entry) = self.sessions.get(&sender_id).map(|r| Arc::clone(r.value()))
        else {
            return;
        };
        let (_, sender_client_id) = sender_entry.identity_snapshot();
        self.handle_log(&sender_entry, &sender_client_id, record, false);
    }

    fn ingest_parsed_topic(&self, sender_id: SessionId, sample: TopicSample) {
        let Some(sender_entry) = self.sessions.get(&sender_id).map(|r| Arc::clone(r.value()))
        else {
            return;
        };
        let (_, sender_client_id) = sender_entry.identity_snapshot();
        self.handle_topic(&sender_entry, &sender_client_id, sample, false);
    }

    fn handle_hello(
        &self,
        sender_entry: &SessionEntry,
        role: ClientRole,
        client_id: Option<String>,
        name: Option<String>,
        hostname: Option<String>,
        topics: Vec<String>,
    ) {
        let old_role = {
            let mut meta = sender_entry.meta.write().expect("session meta lock");
            let previous_role = meta.role;
            let previous_id = meta.client_id.clone();

            meta.role = role;
            if let Some(cid) = trim_non_empty(client_id) {
                meta.client_id = cid;
            }
            if let Some(display) = trim_non_empty(name) {
                meta.name = display;
            } else if meta.name == previous_id {
                meta.name = meta.client_id.clone();
            }
            if let Some(host) = trim_non_empty(hostname) {
                let host_prefix = self.host_prefix();
                let cleaned = resolve_host_candidate(&host, &host_prefix);
                meta.raw_hostname = Some(host);
                meta.hostname = Some(cleaned);
                meta.hostname_explicit = true;
            }
            for topic in topics {
                let trimmed = topic.trim();
                if !trimmed.is_empty() {
                    meta.topics.insert(trimmed.to_string());
                }
            }
            previous_role
        };

        let was_subscriber = is_subscriber_role(old_role);
        let now_subscriber = is_subscriber_role(role);
        if !was_subscriber && now_subscriber {
            self.active_subscribers.fetch_add(1, Ordering::Relaxed);
        } else if was_subscriber && !now_subscriber {
            self.active_subscribers.fetch_sub(1, Ordering::Relaxed);
        }

        if role == ClientRole::Viewer {
            self.send_directory_to(sender_entry);
            if old_role != ClientRole::Viewer {
                self.broadcast_directory(Some(sender_entry.session_id));
            }
        } else {
            self.broadcast_directory(None);
        }
    }

    fn sync_payload_identity(
        &self,
        sender_entry: &SessionEntry,
        payload_host: Option<&str>,
        topic_hint: Option<&str>,
        payload_label: Option<&str>,
    ) -> (Option<String>, bool) {
        let trimmed_payload_host = payload_host.map(str::trim).filter(|s| !s.is_empty());
        let trimmed_label = payload_label.map(str::trim).filter(|s| !s.is_empty());

        {
            let meta = sender_entry.meta.read().expect("session meta lock");
            let needs_label_update = meta.name == meta.client_id
                && trimmed_label.is_some_and(|label| meta.name != label);
            if meta.hostname_explicit && !needs_label_update {
                return (meta.hostname.clone(), false);
            }
        }

        let host_prefix = self.host_prefix();
        let candidate_host = trimmed_payload_host
            .map(|raw| resolve_host_candidate(raw, &host_prefix))
            .or_else(|| {
                topic_hint.and_then(|topic| extract_hostname_with_prefix(topic, &host_prefix))
            });

        let mut meta = sender_entry.meta.write().expect("session meta lock");
        let mut changed = false;

        if !meta.hostname_explicit {
            if let Some(raw_h) = trimmed_payload_host
                && meta.raw_hostname.as_deref() != Some(raw_h)
            {
                meta.raw_hostname = Some(raw_h.to_string());
            }
            if let Some(host) = candidate_host
                && meta.hostname.as_deref() != Some(host.as_str())
            {
                meta.hostname = Some(host);
                changed = true;
            }
        }

        if meta.name == meta.client_id
            && let Some(label) = trimmed_label
            && meta.name != label
        {
            meta.name = label.to_string();
            changed = true;
        }

        (meta.hostname.clone(), changed)
    }

    fn handle_log(
        &self,
        sender_entry: &SessionEntry,
        sender_client_id: &str,
        mut record: LogRecord,
        is_binary: bool,
    ) {
        let (resolved_host, identity_changed) = self.sync_payload_identity(
            sender_entry,
            record.hostname.as_deref(),
            None,
            record.client_id.as_deref(),
        );
        if identity_changed {
            self.broadcast_directory(None);
        }

        if self.active_subscribers.load(Ordering::Relaxed) == 0 {
            return;
        }

        record.client_id = Some(sender_client_id.to_string());
        record.hostname = resolved_host;

        let Some(outbound) = encode_matching_format(&WireFrame::Log(record), is_binary) else {
            return;
        };

        self.fanout(sender_entry.session_id, outbound, |meta| match meta.role {
            ClientRole::Viewer => meta.subscription.matches_client(sender_client_id),
            ClientRole::Legacy => true,
            ClientRole::Producer => false,
        });
    }

    fn handle_topic(
        &self,
        sender_entry: &SessionEntry,
        sender_client_id: &str,
        mut sample: TopicSample,
        is_binary: bool,
    ) {
        let (resolved_host, identity_changed) = self.sync_payload_identity(
            sender_entry,
            sample.hostname.as_deref(),
            Some(sample.topic.as_str()),
            sample.client_id.as_deref(),
        );

        let inserted_new_topic = {
            let already_known = sender_entry
                .meta
                .read()
                .expect("session meta lock")
                .topics
                .contains(&sample.topic);
            if already_known {
                false
            } else {
                let mut meta = sender_entry.meta.write().expect("session meta lock");
                meta.topics.insert(sample.topic.clone())
            }
        };
        if identity_changed || inserted_new_topic {
            self.broadcast_directory(None);
        }

        if self.active_subscribers.load(Ordering::Relaxed) == 0 {
            return;
        }

        let topic_name = sample.topic.clone();
        sample.client_id = Some(sender_client_id.to_string());
        sample.hostname = resolved_host;
        if sample.transport.is_none() {
            sample.transport = Some(sender_entry.transport());
        }

        let Some(outbound) = encode_matching_format(&WireFrame::Topic(sample), is_binary) else {
            return;
        };

        self.fanout(sender_entry.session_id, outbound, |meta| match meta.role {
            ClientRole::Viewer => {
                meta.subscription.matches_client(sender_client_id)
                    && meta.subscription.matches_topic(&topic_name)
            }
            ClientRole::Legacy => true,
            ClientRole::Producer => false,
        });
    }

    fn handle_control(&self, sender_id: SessionId, cmd: ControlCommand) {
        let target_filter = cmd.target.clone();
        let _ = self.control_tx.send(cmd.clone());

        // WebSocket loggers such as awakelion-logger parse UTF-8 JSON text for SET_LEVEL.
        let Some(outbound) = encode_matching_format(&WireFrame::Control(cmd), false) else {
            return;
        };

        self.fanout(sender_id, outbound, |meta| {
            if meta.role == ClientRole::Viewer || meta.transport != TransportKind::WebSocket {
                return false;
            }
            match &target_filter {
                None => true,
                Some(wanted) => {
                    meta.client_id == *wanted || meta.hostname.as_deref() == Some(wanted.as_str())
                }
            }
        });
    }

    fn fanout<F>(&self, sender_id: SessionId, frame: OutboundFrame, mut predicate: F)
    where
        F: FnMut(&SessionMeta) -> bool,
    {
        for entry in self.sessions.iter() {
            let target = entry.value();
            if target.session_id == sender_id {
                continue;
            }
            let should_deliver = {
                let meta = target.meta.read().expect("session meta lock");
                predicate(&meta)
            };
            if should_deliver {
                self.try_send_to(target, frame.clone());
            }
        }
    }

    fn broadcast_directory(&self, exclude_session: Option<SessionId>) {
        let frame = WireFrame::ClientDirectory {
            clients: self.client_directory(),
        };
        self.dispatch_text_to_viewers(
            &frame,
            ViewerTarget::AllExcept(exclude_session),
            "client directory",
        );
    }

    fn send_directory_to(&self, target: &SessionEntry) {
        let frame = WireFrame::ClientDirectory {
            clients: self.client_directory(),
        };
        self.dispatch_text_to_viewers(
            &frame,
            ViewerTarget::Only(target),
            "initial client directory",
        );
    }

    fn dispatch_text_to_viewers(
        &self,
        frame: &WireFrame,
        target: ViewerTarget<'_>,
        label: &'static str,
    ) {
        let text = match encode_text(frame) {
            Ok(text) => text,
            Err(err) => {
                tracing::error!(error = %err, frame = label, "failed to encode viewer frame");
                return;
            }
        };
        let outbound = OutboundFrame::Text(text);
        match target {
            ViewerTarget::Only(entry) => self.try_send_to(entry, outbound),
            ViewerTarget::AllExcept(exclude_session) => {
                for entry in self.sessions.iter() {
                    let session = entry.value();
                    if exclude_session == Some(session.session_id) {
                        continue;
                    }
                    if session.role() == ClientRole::Viewer {
                        self.try_send_to(session, outbound.clone());
                    }
                }
            }
        }
    }

    fn try_send_to(&self, target: &SessionEntry, frame: OutboundFrame) {
        match target.tx.try_send(frame) {
            Ok(()) => {}
            Err(mpsc::error::TrySendError::Full(_)) => {
                target.dropped_frames.fetch_add(1, Ordering::Relaxed);
                self.total_dropped_frames.fetch_add(1, Ordering::Relaxed);
                tracing::debug!(
                    session_id = target.session_id,
                    "outbound queue full; dropped frame for slow client"
                );
            }
            Err(mpsc::error::TrySendError::Closed(_)) => {}
        }
    }
}

fn is_subscriber_role(role: ClientRole) -> bool {
    matches!(role, ClientRole::Viewer | ClientRole::Legacy)
}

enum ViewerTarget<'a> {
    Only(&'a SessionEntry),
    AllExcept(Option<SessionId>),
}

pub(crate) fn trim_non_empty(value: Option<String>) -> Option<String> {
    value
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

pub(crate) async fn wait_for_shutdown(rx: &mut watch::Receiver<bool>) -> bool {
    rx.wait_for(|&stopped| stopped).await.is_ok()
}

fn encode_matching_format(frame: &WireFrame, is_binary: bool) -> Option<OutboundFrame> {
    if is_binary {
        match encode_binary(frame) {
            Ok(bytes) => Some(OutboundFrame::Binary(bytes)),
            Err(err) => {
                tracing::error!(error = %err, "failed to encode binary wire frame");
                None
            }
        }
    } else {
        match encode_text(frame) {
            Ok(text) => Some(OutboundFrame::Text(text)),
            Err(err) => {
                tracing::error!(error = %err, "failed to encode text wire frame");
                None
            }
        }
    }
}
