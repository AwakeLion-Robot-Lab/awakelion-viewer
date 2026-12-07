use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use clap::Parser;

pub const DEFAULT_PORT: u16 = 1234;
pub const FALLBACK_PORTS: [u16; 4] = [8080, 8081, 18080, 18081];
pub const DEFAULT_MAX_QUEUE: usize = 1024;
pub const MAX_FRAME_BYTES: usize = 1_048_576;

fn parse_nonzero_port(raw: &str) -> Result<u16, String> {
    let port: u16 = raw
        .parse()
        .map_err(|_| format!("invalid port '{raw}': must be between 1 and 65535"))?;
    if port == 0 {
        return Err("port must be between 1 and 65535".to_string());
    }
    Ok(port)
}

#[derive(Debug, Clone, Parser)]
#[command(
    name = "awakelion-viewer",
    version,
    about = "Lightweight real-time log and topic viewer server"
)]
pub struct ServerConfig {
    /// Listen IP address.
    #[arg(
        short = 'H',
        long,
        env = "AWAKELION_HOST",
        default_value_t = IpAddr::V4(Ipv4Addr::UNSPECIFIED)
    )]
    pub host: IpAddr,

    /// Listen TCP port (1..=65535). Defaults to 1234 with automatic fallback when omitted.
    #[arg(
        short,
        long,
        env = "AWAKELION_PORT",
        value_parser = parse_nonzero_port
    )]
    pub port: Option<u16>,
}

impl ServerConfig {
    pub fn socket_addr_for(&self, port: u16) -> SocketAddr {
        SocketAddr::new(self.host, port)
    }
}
