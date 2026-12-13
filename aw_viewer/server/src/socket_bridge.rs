use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::{Arc, RwLock};

use awakelion_protocol::{
    PayloadEncoding, SocketFraming, SocketKind, SocketStreamConfig, StreamStateKind, TransportKind,
};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::net::{TcpListener, TcpStream, UdpSocket};
use tokio::sync::watch;
use tokio::task::{JoinHandle, JoinSet};

use crate::config::MAX_FRAME_BYTES;
use crate::decoder::DecoderRegistry;
use crate::hub::{Hub, trim_non_empty, wait_for_shutdown};
use crate::ingest::{
    RawInbound, StatusCallback, StreamIngestor, StreamIngestorConfig, StreamMetrics, now_timestamp,
};

const MAX_UDP_DATAGRAM_BYTES: usize = 65_535;
const MAX_TOPIC_HEADER_BYTES: usize = 256;

pub struct SocketStreamRuntime {
    pub hub: Arc<Hub>,
    pub decoder: Arc<DecoderRegistry>,
    pub global_host_prefix: Arc<RwLock<String>>,
    pub metrics: Arc<StreamMetrics>,
    pub on_status_change: Option<StatusCallback>,
}

pub struct RunningSocketStream {
    pub bound_addr: SocketAddr,
    stop_tx: watch::Sender<bool>,
    task: JoinHandle<()>,
}

impl RunningSocketStream {
    pub async fn stop_and_join(self) {
        let _ = self.stop_tx.send(true);
        let _ = self.task.await;
    }
}

pub async fn start_socket_stream(
    stream_id: String,
    config: SocketStreamConfig,
    runtime: SocketStreamRuntime,
) -> Result<RunningSocketStream, String> {
    let parsed_addr: SocketAddr = config
        .bind_addr
        .trim()
        .parse()
        .map_err(|err| format!("invalid socket bind address '{}': {err}", config.bind_addr))?;

    match config.kind {
        SocketKind::Udp => start_udp_stream(stream_id, parsed_addr, config, runtime).await,
        SocketKind::Tcp => start_tcp_stream(stream_id, parsed_addr, config, runtime).await,
    }
}

async fn bind_udp_socket(addr: SocketAddr) -> Result<(UdpSocket, SocketAddr), String> {
    match addr.ip() {
        IpAddr::V4(v4) if v4.is_multicast() => {
            let bind_addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), addr.port());
            let socket = UdpSocket::bind(bind_addr).await.map_err(|err| {
                format!("failed to bind UDP multicast port {}: {err}", addr.port())
            })?;
            socket
                .join_multicast_v4(v4, Ipv4Addr::UNSPECIFIED)
                .map_err(|err| format!("failed to join UDP multicast group {v4}: {err}"))?;
            let bound = socket.local_addr().unwrap_or(bind_addr);
            Ok((socket, SocketAddr::new(IpAddr::V4(v4), bound.port())))
        }
        IpAddr::V6(v6) if v6.is_multicast() => {
            let bind_addr = SocketAddr::new(IpAddr::V6(Ipv6Addr::UNSPECIFIED), addr.port());
            let socket = UdpSocket::bind(bind_addr).await.map_err(|err| {
                format!("failed to bind UDPv6 multicast port {}: {err}", addr.port())
            })?;
            socket
                .join_multicast_v6(&v6, 0)
                .map_err(|err| format!("failed to join UDPv6 multicast group {v6}: {err}"))?;
            let bound = socket.local_addr().unwrap_or(bind_addr);
            Ok((socket, SocketAddr::new(IpAddr::V6(v6), bound.port())))
        }
        _ => {
            let socket = UdpSocket::bind(addr)
                .await
                .map_err(|err| format!("failed to bind UDP socket {addr}: {err}"))?;
            let bound = socket.local_addr().unwrap_or(addr);
            Ok((socket, bound))
        }
    }
}

async fn start_udp_stream(
    stream_id: String,
    addr: SocketAddr,
    config: SocketStreamConfig,
    runtime: SocketStreamRuntime,
) -> Result<RunningSocketStream, String> {
    let SocketStreamRuntime {
        hub,
        decoder,
        global_host_prefix,
        metrics,
        on_status_change,
    } = runtime;
    let (socket, bound_addr) = bind_udp_socket(addr).await?;
    metrics.set_endpoint(bound_addr.to_string());
    metrics.set_state(StreamStateKind::Active, None);

    let (stop_tx, mut stop_rx) = watch::channel(false);
    let mut shutdown_rx = hub.subscribe_shutdown();
    let default_topic = trim_non_empty(config.default_topic);
    let prefix_override = trim_non_empty(config.host_prefix);
    let encoding = config.encoding;
    let framing = config.framing;

    tracing::info!(
        stream_id = %stream_id,
        %bound_addr,
        ?encoding,
        ?framing,
        "udp socket stream active"
    );

    let task = tokio::spawn(async move {
        let mut ingestor = StreamIngestor::new(StreamIngestorConfig {
            hub,
            stream_id: stream_id.clone(),
            transport: TransportKind::Udp,
            decoder,
            global_host_prefix,
            prefix_override,
            metrics: Arc::clone(&metrics),
            on_status_change: on_status_change.clone(),
        });
        let mut buf = vec![0u8; MAX_UDP_DATAGRAM_BYTES];
        let mut had_error = false;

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
                recv = socket.recv_from(&mut buf) => {
                    match recv {
                        Ok((n, peer)) => {
                            if n == 0 {
                                continue;
                            }
                            let packet = &buf[..n];
                            let (topic, payload_bytes) = split_socket_packet(
                                packet,
                                framing,
                                default_topic.as_deref(),
                                peer,
                                TransportKind::Udp,
                            );
                            ingestor.ingest_raw(RawInbound {
                                topic: &topic,
                                payload: payload_bytes,
                                raw_byte_len: n,
                                encoding_hint: encoding.as_str(),
                                preferred: encoding,
                                attachment: None,
                                peer_addr: Some(peer),
                                transport_timestamp: Some(now_timestamp()),
                            });
                        }
                        Err(err) => {
                            tracing::warn!(stream_id = %stream_id, error = %err, "udp receive error");
                            metrics.set_state(StreamStateKind::Error, Some(err.to_string()));
                            had_error = true;
                            break;
                        }
                    }
                }
            }
        }

        drop(ingestor);
        if !had_error {
            metrics.set_state(StreamStateKind::Stopped, None);
        }
        if let Some(cb) = &on_status_change {
            cb();
        }
        tracing::info!(stream_id = %stream_id, had_error, "udp socket stream stopped");
    });

    Ok(RunningSocketStream {
        bound_addr,
        stop_tx,
        task,
    })
}

struct TcpConnectionContext {
    stream_id: String,
    encoding: PayloadEncoding,
    framing: SocketFraming,
    default_topic: Option<String>,
    prefix_override: Option<String>,
    hub: Arc<Hub>,
    decoder: Arc<DecoderRegistry>,
    global_host_prefix: Arc<RwLock<String>>,
    metrics: Arc<StreamMetrics>,
    on_status_change: Option<StatusCallback>,
}

async fn start_tcp_stream(
    stream_id: String,
    addr: SocketAddr,
    config: SocketStreamConfig,
    runtime: SocketStreamRuntime,
) -> Result<RunningSocketStream, String> {
    let SocketStreamRuntime {
        hub,
        decoder,
        global_host_prefix,
        metrics,
        on_status_change,
    } = runtime;
    let listener = TcpListener::bind(addr)
        .await
        .map_err(|err| format!("failed to bind TCP socket {addr}: {err}"))?;
    let bound_addr = listener.local_addr().unwrap_or(addr);
    metrics.set_endpoint(bound_addr.to_string());
    metrics.set_state(StreamStateKind::Active, None);

    let (stop_tx, mut stop_rx) = watch::channel(false);
    let mut shutdown_rx = hub.subscribe_shutdown();
    let default_topic = trim_non_empty(config.default_topic);
    let prefix_override = trim_non_empty(config.host_prefix);
    let encoding = config.encoding;
    let framing = config.framing;

    tracing::info!(
        stream_id = %stream_id,
        %bound_addr,
        ?encoding,
        ?framing,
        "tcp socket stream active"
    );

    let conn_ctx = Arc::new(TcpConnectionContext {
        stream_id: stream_id.clone(),
        encoding,
        framing,
        default_topic,
        prefix_override,
        hub: Arc::clone(&hub),
        decoder,
        global_host_prefix,
        metrics: Arc::clone(&metrics),
        on_status_change: on_status_change.clone(),
    });

    let task = tokio::spawn(async move {
        let mut conn_tasks = JoinSet::new();
        let mut had_error = false;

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
                accepted = listener.accept() => {
                    match accepted {
                        Ok((stream, peer)) => {
                            let ctx = Arc::clone(&conn_ctx);
                            let conn_stop_rx = stop_rx.clone();
                            let conn_shutdown_rx = hub.subscribe_shutdown();

                            conn_tasks.spawn(async move {
                                handle_tcp_connection(
                                    stream,
                                    peer,
                                    ctx,
                                    conn_stop_rx,
                                    conn_shutdown_rx,
                                )
                                .await;
                            });
                        }
                        Err(err) => {
                            tracing::warn!(stream_id = %stream_id, error = %err, "tcp accept error");
                            metrics.set_state(StreamStateKind::Error, Some(err.to_string()));
                            had_error = true;
                            break;
                        }
                    }
                }
                Some(_) = conn_tasks.join_next(), if !conn_tasks.is_empty() => {}
            }
        }

        conn_tasks.abort_all();
        while conn_tasks.join_next().await.is_some() {}
        if !had_error {
            metrics.set_state(StreamStateKind::Stopped, None);
        }
        if let Some(cb) = &on_status_change {
            cb();
        }
        tracing::info!(stream_id = %stream_id, had_error, "tcp socket stream stopped");
    });

    Ok(RunningSocketStream {
        bound_addr,
        stop_tx,
        task,
    })
}

async fn handle_tcp_connection(
    stream: TcpStream,
    peer: SocketAddr,
    ctx: Arc<TcpConnectionContext>,
    mut stop_rx: watch::Receiver<bool>,
    mut shutdown_rx: watch::Receiver<bool>,
) {
    let mut reader = BufReader::new(stream);
    let mut ingestor = StreamIngestor::new(StreamIngestorConfig {
        hub: Arc::clone(&ctx.hub),
        stream_id: ctx.stream_id.clone(),
        transport: TransportKind::Tcp,
        decoder: Arc::clone(&ctx.decoder),
        global_host_prefix: Arc::clone(&ctx.global_host_prefix),
        prefix_override: ctx.prefix_override.clone(),
        metrics: Arc::clone(&ctx.metrics),
        on_status_change: ctx.on_status_change.clone(),
    });

    let effective_framing = match ctx.framing {
        SocketFraming::Auto => {
            let first_byte = tokio::select! {
                biased;
                stopped = wait_for_shutdown(&mut shutdown_rx) => if stopped { return; } else { None },
                stopped = wait_for_shutdown(&mut stop_rx) => if stopped { return; } else { None },
                peek = reader.fill_buf() => match peek {
                    Ok(buf) if !buf.is_empty() => Some(buf[0]),
                    _ => return,
                }
            };
            match first_byte {
                Some(b)
                    if matches!(
                        ctx.encoding,
                        PayloadEncoding::Protobuf | PayloadEncoding::FlatBuffers
                    ) || b < 0x20 =>
                {
                    SocketFraming::LengthPrefixedU32
                }
                _ => SocketFraming::Newline,
            }
        }
        other => other,
    };

    loop {
        let frame_res = tokio::select! {
            biased;
            stopped = wait_for_shutdown(&mut shutdown_rx) => {
                if stopped {
                    break;
                }
                continue;
            }
            stopped = wait_for_shutdown(&mut stop_rx) => {
                if stopped {
                    break;
                }
                continue;
            }
            res = read_tcp_frame(&mut reader, effective_framing) => res,
        };

        let Some((explicit_topic, raw_bytes)) = (match frame_res {
            Ok(Some(frame)) => Some(frame),
            Ok(None) => break,
            Err(err) => {
                tracing::debug!(
                    stream_id = %ctx.stream_id,
                    %peer,
                    error = %err,
                    "tcp connection closed"
                );
                break;
            }
        }) else {
            break;
        };

        if raw_bytes.is_empty() {
            continue;
        }

        let (topic, payload_bytes) = if let Some(topic) = explicit_topic {
            (topic, raw_bytes.as_slice())
        } else if effective_framing == SocketFraming::Newline {
            split_text_line(&raw_bytes, ctx.default_topic.as_deref(), peer)
        } else {
            let packet_framing = if ctx.framing == SocketFraming::Auto {
                SocketFraming::Auto
            } else {
                effective_framing
            };
            split_socket_packet(
                &raw_bytes,
                packet_framing,
                ctx.default_topic.as_deref(),
                peer,
                TransportKind::Tcp,
            )
        };

        ingestor.ingest_raw(RawInbound {
            topic: &topic,
            payload: payload_bytes,
            raw_byte_len: raw_bytes.len(),
            encoding_hint: ctx.encoding.as_str(),
            preferred: ctx.encoding,
            attachment: None,
            peer_addr: Some(peer),
            transport_timestamp: Some(now_timestamp()),
        });
    }
}

async fn read_tcp_frame(
    reader: &mut BufReader<TcpStream>,
    framing: SocketFraming,
) -> std::io::Result<Option<(Option<String>, Vec<u8>)>> {
    match framing {
        SocketFraming::Newline | SocketFraming::Datagram => {
            let mut line = Vec::new();
            let read = reader.read_until(b'\n', &mut line).await?;
            if read == 0 {
                return Ok(None);
            }
            if line.len() > MAX_FRAME_BYTES {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "tcp line exceeds max frame size",
                ));
            }
            while matches!(line.last(), Some(b'\n' | b'\r')) {
                line.pop();
            }
            if line.is_empty() {
                return Ok(Some((None, Vec::new())));
            }
            Ok(Some((None, line)))
        }
        SocketFraming::TopicPrefixU16 => {
            let mut header = [0u8; 2];
            match reader.read_exact(&mut header).await {
                Ok(_) => {}
                Err(err) if err.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
                Err(err) => return Err(err),
            }
            let topic_len = u16::from_be_bytes(header) as usize;
            if topic_len == 0 || topic_len > MAX_TOPIC_HEADER_BYTES {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("invalid topic prefix length {topic_len}"),
                ));
            }
            let mut topic_buf = vec![0u8; topic_len];
            reader.read_exact(&mut topic_buf).await?;
            let topic = String::from_utf8(topic_buf).map_err(|_| {
                std::io::Error::new(std::io::ErrorKind::InvalidData, "non-utf8 tcp topic header")
            })?;

            let mut len_buf = [0u8; 4];
            reader.read_exact(&mut len_buf).await?;
            let payload_len = u32::from_be_bytes(len_buf) as usize;
            if payload_len > MAX_FRAME_BYTES {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("tcp payload length {payload_len} exceeds limit"),
                ));
            }
            let mut payload = vec![0u8; payload_len];
            reader.read_exact(&mut payload).await?;
            Ok(Some((Some(topic), payload)))
        }
        SocketFraming::LengthPrefixedU32 | SocketFraming::TopicPrefixNul | SocketFraming::Auto => {
            let mut len_buf = [0u8; 4];
            match reader.read_exact(&mut len_buf).await {
                Ok(_) => {}
                Err(err) if err.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
                Err(err) => return Err(err),
            }
            let frame_len = u32::from_be_bytes(len_buf) as usize;
            if frame_len == 0 {
                return Ok(Some((None, Vec::new())));
            }
            if frame_len > MAX_FRAME_BYTES {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("tcp frame length {frame_len} exceeds limit"),
                ));
            }
            let mut body = vec![0u8; frame_len];
            reader.read_exact(&mut body).await?;
            Ok(Some((None, body)))
        }
    }
}

fn split_socket_packet<'a>(
    bytes: &'a [u8],
    framing: SocketFraming,
    default_topic: Option<&str>,
    peer: SocketAddr,
    transport: TransportKind,
) -> (String, &'a [u8]) {
    let fallback = || fallback_topic(default_topic, peer, transport);

    match framing {
        SocketFraming::Datagram | SocketFraming::Newline | SocketFraming::LengthPrefixedU32 => {
            (fallback(), bytes)
        }
        SocketFraming::TopicPrefixU16 => split_u16_topic_prefix(bytes)
            .map(|(t, p)| (t.to_string(), p))
            .unwrap_or_else(|| (fallback(), bytes)),
        SocketFraming::TopicPrefixNul => split_nul_topic_prefix(bytes)
            .map(|(t, p)| (t.to_string(), p))
            .unwrap_or_else(|| (fallback(), bytes)),
        SocketFraming::Auto => {
            if matches!(bytes.first(), Some(b'{' | b'[')) {
                return (fallback(), bytes);
            }
            if let Some((topic, payload)) = split_nul_topic_prefix(bytes) {
                return (topic.to_string(), payload);
            }
            if let Some((topic, payload)) = split_u16_topic_prefix(bytes)
                && topic.contains('/')
            {
                return (topic.to_string(), payload);
            }
            (fallback(), bytes)
        }
    }
}

fn split_text_line<'a>(
    line: &'a [u8],
    default_topic: Option<&str>,
    peer: SocketAddr,
) -> (String, &'a [u8]) {
    let fallback = || fallback_topic(default_topic, peer, TransportKind::Tcp);
    if matches!(line.first(), Some(b'{' | b'[')) {
        return (fallback(), line);
    }
    if let Ok(text) = std::str::from_utf8(line) {
        if let Some((prefix, rest)) = text.split_once('\0')
            && is_valid_topic_token(prefix)
        {
            return (prefix.to_string(), rest.as_bytes());
        }
        if let Some((prefix, rest)) = text.split_once([' ', '\t'])
            && prefix.contains('/')
            && is_valid_topic_token(prefix)
        {
            let trimmed_rest = rest.trim_start();
            if !trimmed_rest.is_empty() {
                return (prefix.to_string(), trimmed_rest.as_bytes());
            }
        }
    }
    (fallback(), line)
}

fn split_nul_topic_prefix(bytes: &[u8]) -> Option<(&str, &[u8])> {
    let search_len = bytes.len().min(MAX_TOPIC_HEADER_BYTES + 1);
    let nul_pos = bytes[..search_len].iter().position(|&b| b == 0)?;
    if nul_pos == 0 {
        return None;
    }
    let topic = std::str::from_utf8(&bytes[..nul_pos]).ok()?;
    if !is_valid_topic_token(topic) {
        return None;
    }
    Some((topic, &bytes[nul_pos + 1..]))
}

fn split_u16_topic_prefix(bytes: &[u8]) -> Option<(&str, &[u8])> {
    if bytes.len() < 3 {
        return None;
    }
    let len = u16::from_be_bytes([bytes[0], bytes[1]]) as usize;
    if len == 0 || len > MAX_TOPIC_HEADER_BYTES || 2 + len > bytes.len() {
        return None;
    }
    let topic = std::str::from_utf8(&bytes[2..2 + len]).ok()?;
    if !is_valid_topic_token(topic) {
        return None;
    }
    Some((topic, &bytes[2 + len..]))
}

fn is_valid_topic_token(raw: &str) -> bool {
    !raw.is_empty()
        && raw.len() <= MAX_TOPIC_HEADER_BYTES
        && raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.' | b':'))
}

fn fallback_topic(
    default_topic: Option<&str>,
    peer: SocketAddr,
    transport: TransportKind,
) -> String {
    default_topic
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("{}/{}", transport.as_str(), peer.ip()))
}
