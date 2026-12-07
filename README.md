<div align="center">
  <img src="aw_viewer/viewer/assets/awakelion_logo.svg" alt="Awakelion Viewer Logo" width="88" height="88" />
  <h1>Awakelion Viewer</h1>
  <p>
    <a href="https://github.com/AwakeLion-Robot-Lab/awakelion-viewer/actions/workflows/ci.yml"><img src="https://github.com/AwakeLion-Robot-Lab/awakelion-viewer/actions/workflows/ci.yml/badge.svg" alt="CI" /></a>
    <a href="https://github.com/AwakeLion-Robot-Lab/awakelion-viewer/releases"><img src="https://img.shields.io/github/v/release/AwakeLion-Robot-Lab/awakelion-viewer?display_name=tag" alt="Release" /></a>
    <img src="https://img.shields.io/badge/Rust-2024-141518?logo=rust" alt="Rust 2024" />
    <a href="LICENSE"><img src="https://img.shields.io/badge/License-Apache--2.0-c51e38" alt="Apache-2.0 License" /></a>
  </p>
  <p>
    English | <a href="README.zh-CN.md">简体中文</a>
  </p>
  <p>
    <a href="https://github.com/AwakeLion-Robot-Lab/awakelion-viewer/releases">Releases</a> ·
    <a href="CHANGELOG.md">Changelog</a> ·
    <a href="aw_viewer/">Source code</a> ·
    <a href="docker-compose.yml">Docker Compose</a> ·
    <a href="LICENSE">License</a>
  </p>
</div>

Single-binary real-time log and topic viewer written in Rust 2024. It packages a multi-protocol relay (WebSocket, Zenoh, UDP, TCP), a runtime Protobuf compiler and decoder, and an embedded Leptos WebAssembly UI with English/Chinese and light/dark switching.

- Stream, filter, and remotely control (`SET_LEVEL`) structured logs from `awakelion-logger` and other producers.
- Monitor topics and rates across WebSocket, Zenoh, UDP, and TCP with real-time hostname and protocol bubbles (`WS`, `ZENOH`, `UDP`, `TCP`, `PB`).
- Configure the host prefix (`<prefix>/<hostname>/<topic>`), start or stop transport streams, and compile `.proto` schemas directly in the browser UI.

## Quick Start

### Run (Linux / Windows)

Download an archive from [GitHub Releases](https://github.com/AwakeLion-Robot-Lab/awakelion-viewer/releases) (`linux-x86_64`, `linux-aarch64`, or `windows-x86_64`), extract it, and run:

- **Linux**: `./awakelion-viewer --host 0.0.0.0 --port 1234`
- **Windows (PowerShell)**: `.\awakelion-viewer.exe --host 0.0.0.0 --port 1234`

Open `http://127.0.0.1:1234` in a browser. Append `?ws=ws://<host>:<port>/ws` to point the UI at another relay address.

### Build (Linux / Windows)

Requires Rust 2024, `wasm32-unknown-unknown`, and [Trunk](https://trunkrs.dev/):

```bash
rustup target add wasm32-unknown-unknown
cargo install --locked trunk
```

Build the WebAssembly frontend and the single-binary server:

```bash
cd aw_viewer/viewer
trunk build --release
cd ../..
cargo build --release -p awakelion-server --bin awakelion-viewer
```

The compiled executable is written to `./target/release/awakelion-viewer` (Linux) or `.\target\release\awakelion-viewer.exe` (Windows).

### Docker Compose

```bash
docker compose up --build
```

The container exposes port `1234` (also mapped to `5173:1234`). Open `http://localhost:1234` in a browser and connect WebSocket producers to `ws://localhost:1234/ws`.

### Configuration

| Option              | Environment variable | Default   | Description                    |
| ------------------- | -------------------- | --------- | ------------------------------ |
| `-H, --host <HOST>` | `AWAKELION_HOST`     | `0.0.0.0` | Listen IP address.             |
| `-p, --port <PORT>` | `AWAKELION_PORT`     | `1234`    | Listen TCP port (`1..=65535`). |

Host prefix, Zenoh settings, UDP/TCP listeners, and `.proto` schemas are configured live in the top-right **Protocols** drawer.

## Key concepts

| Crate                  | Path                         | Role                                                                                                                 |
| ---------------------- | ---------------------------- | -------------------------------------------------------------------------------------------------------------------- |
| `awakelion-protocol`   | [aw_viewer/protocol](aw_viewer/protocol) | Wire codecs (JSON/MessagePack), log normalization, `host_prefix` extraction, runtime models, buffers, topic tracker. |
| `awakelion-server`     | [aw_viewer/server](aw_viewer/server)     | `tokio`/`axum` relay, `zenoh` & UDP/TCP streams, `protox` + `prost-reflect` decoder, `/healthz`, embedded UI assets. |
| `awakelion-viewer-web` | [aw_viewer/viewer](aw_viewer/viewer)     | Leptos WASM client with host/protocol bubbles, **Protocols** drawer, EN/ZH & light/dark toggles.                     |

- **Host prefix and bubbles**: Default prefix `awakelion` (editable live in **Protocols → Host Prefix**) extracts `<hostname>` from `<prefix>/<hostname>/<topic>` across all transports and shows active transport and `PB` badges in the top bubble bar.
- **Shared decoder registry**: Compiles `.proto` files at runtime (including `google.protobuf.*`), decodes Protobuf, JSON, MessagePack, and UTF-8 text, and emits hex summaries above `256 KiB`.
- **Per-session backpressure**: Each session has a `1024`-frame queue (`1 MiB` max frame); slow viewers drop newer frames without blocking producers.

## Examples

### Configure streams and Protobuf in the UI

1. Click **Protocols** → set **Host Prefix** (e.g. `my-lab/fleet`) → **Apply**.
2. In **Streams**: configure **Zenoh** (optional peers/routers and key expression) or add concurrent **UDP** / **TCP** listeners with packet framing (`auto`, `datagram`, `newline`, `length_prefixed_u32`, `topic_prefix_nul`, `topic_prefix_u16`) and encoding (`auto`, `protobuf`, `json`, `msgpack`, `text`).
3. In **Protobuf**: upload one or more `.proto` files together (batch-compiled for cross-file imports), click any loaded chip to edit inline, and set a default type or topic glob binding (e.g. `**/imu`).

### Connect WebSocket producers and loggers

```text
ws://<host>:1234/ws?role=producer&client=planner-01&hostname=my-lab/fleet/robot-a&name=Planner
ws://<host>:1234/ws?role=producer&topic=my-lab/fleet/orin-01/imu&encoding=protobuf
ws://<host>:1234/
```

Headers `X-Awakelion-Hostname` and `X-Hostname` are also supported. `awakelion-logger` (`ix-websocket`) MessagePack/JSON frames normalize automatically and receive `SET_LEVEL` as UTF-8 JSON (`{"kind":"control","command":"SET_LEVEL","level":"INFO","target":"robot-a"}`). Health probe: `GET /healthz`.

## Troubleshooting

- **Verbose logs**: `RUST_LOG=awakelion_server=debug,tower_http=debug ./awakelion-viewer`
- **Dropped frames**: Check `dropped_frames` from `GET /healthz` for slow browser tabs.
- **No Zenoh data**: Verify Zenoh is enabled in **Protocols → Streams**, check peer/router addresses (or `ZENOH_CONFIG`), and match the key expression to your publisher.
- **Hex preview on Protobuf**: Upload all dependent `.proto` files together in **Protocols → Protobuf** and bind the topic pattern or default message type.

## Contributing

Run the checks in [.pre-commit-config.yaml](.pre-commit-config.yaml) and [.github/workflows/ci.yml](.github/workflows/ci.yml) before opening a pull request. Tagging `v*` triggers [.github/workflows/release.yml](.github/workflows/release.yml) to publish Linux and Windows binaries.

Licensed under the [Apache License 2.0](LICENSE).
