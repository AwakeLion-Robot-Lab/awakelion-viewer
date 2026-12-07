use std::io::{self, ErrorKind, IsTerminal};
use std::thread;

use awakelion_server::config::{DEFAULT_PORT, FALLBACK_PORTS, ServerConfig};
use awakelion_server::run_with_listener;
use clap::Parser;
use tokio::net::TcpListener;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

const MIN_WORKER_THREADS: usize = 2;
const MAX_WORKER_THREADS: usize = 4;
const MAX_BLOCKING_THREADS: usize = 4;

async fn wait_first_shutdown_signal() {
    #[cfg(windows)]
    {
        let mut ctrl_c =
            tokio::signal::windows::ctrl_c().expect("failed to install Windows Ctrl+C handler");
        let mut ctrl_break = tokio::signal::windows::ctrl_break()
            .expect("failed to install Windows Ctrl+Break handler");
        let mut ctrl_close = tokio::signal::windows::ctrl_close()
            .expect("failed to install Windows console close handler");
        let mut ctrl_shutdown = tokio::signal::windows::ctrl_shutdown()
            .expect("failed to install Windows shutdown handler");

        tokio::select! {
            _ = ctrl_c.recv() => {}
            _ = ctrl_break.recv() => {}
            _ = ctrl_close.recv() => {}
            _ = ctrl_shutdown.recv() => {}
        }
    }

    #[cfg(unix)]
    {
        let ctrl_c = async {
            tokio::signal::ctrl_c()
                .await
                .expect("failed to install SIGINT handler");
        };
        let terminate = async {
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
                .expect("failed to install SIGTERM handler")
                .recv()
                .await;
        };

        tokio::select! {
            _ = ctrl_c => {}
            _ = terminate => {}
        }
    }
}

async fn shutdown_signal() {
    wait_first_shutdown_signal().await;
    tracing::info!("shutdown signal received, stopping server");

    // Allow a second Ctrl+C to force immediate exit if teardown is still in flight.
    tokio::spawn(async {
        if tokio::signal::ctrl_c().await.is_ok() {
            tracing::warn!("second shutdown signal received, exiting immediately");
            std::process::exit(130);
        }
    });
}

async fn bind_listener(config: &ServerConfig) -> io::Result<TcpListener> {
    if let Some(explicit_port) = config.port {
        let addr = config.socket_addr_for(explicit_port);
        return TcpListener::bind(addr).await;
    }

    let default_addr = config.socket_addr_for(DEFAULT_PORT);
    match TcpListener::bind(default_addr).await {
        Ok(listener) => Ok(listener),
        Err(first_err)
            if matches!(
                first_err.kind(),
                ErrorKind::PermissionDenied | ErrorKind::AddrInUse
            ) =>
        {
            tracing::warn!(
                addr = %default_addr,
                error = %first_err,
                "default port is unavailable; trying fallback ports"
            );
            for port in FALLBACK_PORTS.into_iter().chain(std::iter::once(0)) {
                let candidate = config.socket_addr_for(port);
                match TcpListener::bind(candidate).await {
                    Ok(listener) => return Ok(listener),
                    Err(err)
                        if matches!(
                            err.kind(),
                            ErrorKind::PermissionDenied | ErrorKind::AddrInUse
                        ) =>
                    {
                        continue;
                    }
                    Err(err) => return Err(err),
                }
            }
            Err(first_err)
        }
        Err(err) => Err(err),
    }
}

fn main() {
    let worker_threads = thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(MIN_WORKER_THREADS)
        .clamp(MIN_WORKER_THREADS, MAX_WORKER_THREADS);

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(worker_threads)
        .max_blocking_threads(MAX_BLOCKING_THREADS)
        .thread_name("awakelion-rt")
        .enable_all()
        .build()
        .expect("failed to build tokio runtime");

    runtime.block_on(async_main());
}

async fn async_main() {
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| {
                "awakelion_viewer=info,awakelion_server=info,tower_http=info".into()
            }),
        )
        .with(
            tracing_subscriber::fmt::layer()
                .with_ansi(cfg!(not(windows)) && io::stdout().is_terminal()),
        )
        .init();

    let config = ServerConfig::parse();

    let listener = match bind_listener(&config).await {
        Ok(listener) => listener,
        Err(err) => {
            let requested = config.socket_addr_for(config.port.unwrap_or(DEFAULT_PORT));
            tracing::error!(
                addr = %requested,
                error = %err,
                "failed to bind tcp listener; try another port with --port <PORT>"
            );
            std::process::exit(1);
        }
    };

    let bound_addr = listener
        .local_addr()
        .unwrap_or_else(|_| config.socket_addr_for(config.port.unwrap_or(DEFAULT_PORT)));
    let url_host = if bound_addr.ip().is_unspecified() {
        "127.0.0.1".to_string()
    } else {
        bound_addr.ip().to_string()
    };
    let port = bound_addr.port();

    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        %bound_addr,
        url = %format!("http://{url_host}:{port}"),
        ws = %format!("ws://{url_host}:{port}/ws"),
        "awakelion-viewer server listening (press Ctrl+C or close window to stop)"
    );

    if let Err(err) = run_with_listener(listener, true, shutdown_signal()).await {
        tracing::error!(error = %err, "server exited with error");
        std::process::exit(1);
    }

    tracing::info!("awakelion-viewer server stopped");
    std::process::exit(0);
}
