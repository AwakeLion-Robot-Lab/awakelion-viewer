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
    <a href="https://github.com/AwakeLion-Robot-Lab/awakelion-viewer/releases">Releases</a> |
    <a href="CHANGELOG.md">Changelog</a> |
    <a href="aw_viewer/">Source code</a> |
    <a href="docker-compose.yml">Docker Compose</a> |
    <a href="LICENSE">License</a>
  </p>
</div>

Awakelion Viewer is a single-binary real-time log and topic viewer written in Rust 2024. It packages a multi-protocol relay (WebSocket, Zenoh, UDP, TCP), in-process Protobuf and FlatBuffers compilers and decoders, and an embedded Leptos WebAssembly interface in one executable.

Use Awakelion Viewer to:

- Stream, search, and filter structured logs by host, node, keyword, and minimum log level (`DEBUG` through `FATAL`), while dispatching `SET_LEVEL` control commands to remote nodes.
- Monitor topics and publish rates across WebSocket, Zenoh, UDP, and TCP from an inline online/offline device bar with protocol badges (`WS`, `ZENOH`, `UDP`, `TCP`, `PB`, `FB`) and topic or node counters (`1t` for 1 topic, `1c` for 1 connected node).
- Edit the host prefix (`<prefix>/<hostname>/<topic>`), manage transport listeners, and upload `.proto` and `.fbs` schemas at runtime inside the browser drawer.
- Switch between English and Simplified Chinese or dark and light themes from the top bar.

## Quick Start

### Run (Linux / Windows)

Download an archive from [GitHub Releases](https://github.com/AwakeLion-Robot-Lab/awakelion-viewer/releases) (`linux-x86_64`, `linux-aarch64`, or `windows-x86_64`) and extract it:

- **Linux**: `./awakelion-viewer` (or `./awakelion-viewer --host 0.0.0.0 --port 1234`)
- **Windows**: Double-click `awakelion-viewer.exe` or run `.\awakelion-viewer.exe` in PowerShell.

The server prints its active URL (`url=http://127.0.0.1:<port>`) in the terminal. Open that URL in a browser, and press `Ctrl+C` or close the console window to stop the server. Append `?ws=ws://<host>:<port>/ws` to the page URL to connect the UI to another relay server.

### Build (Linux / Windows)

Building from source requires Rust 2024, the `wasm32-unknown-unknown` target, and [Trunk](https://trunk-rs.github.io/trunk/):

```bash
rustup target add wasm32-unknown-unknown
cargo install --locked trunk
```

Build the WebAssembly frontend, then compile the single-binary server:

```bash
cd aw_viewer/viewer
trunk build --release
cd ../..
cargo build --locked --release -p awakelion-server --bin awakelion-viewer
```

The executable is written to `./target/release/awakelion-viewer` on Linux or `.\target\release\awakelion-viewer.exe` on Windows.

### Docker Compose

```bash
docker compose up --build
```

The container exposes port `1234` (also mapped to `5173:1234`). Open `http://localhost:1234` in a browser and connect WebSocket producers to `ws://localhost:1234/ws`.

### Configuration

| Option              | Environment variable | Default   | Description                                                                              |
| ------------------- | -------------------- | --------- | ---------------------------------------------------------------------------------------- |
| `-H, --host <HOST>` | `AWAKELION_HOST`     | `0.0.0.0` | Listen IP address.                                                                       |
| `-p, --port <PORT>` | `AWAKELION_PORT`     | `1234`    | Listen TCP port (`1..=65535`). When omitted, falls back automatically if `1234` is busy. |

Host prefix, Zenoh settings, UDP/TCP listeners, and `.proto` / `.fbs` schemas are configured live in the top-right settings drawer.

## Key concepts

| Crate                  | Path                                     | Role                                                                                                                               |
| ---------------------- | ---------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------- |
| `awakelion-protocol`   | [aw_viewer/protocol](aw_viewer/protocol) | JSON/MessagePack codecs, log normalization and severity ranking, `host_prefix` parsing, runtime stream and schema models, buffers. |
| `awakelion-server`     | [aw_viewer/server](aw_viewer/server)     | Bounded-thread `tokio`/`axum` relay, Zenoh and UDP/TCP bridges, Protobuf (`protox` + `prost-reflect`) and FlatBuffers (`planus-translation`) decoders, `/healthz`. |
| `awakelion-viewer-web` | [aw_viewer/viewer](aw_viewer/viewer)     | Leptos WASM UI with online/offline device groups, frame-batched virtual log and topic views, and settings drawer.                  |

- **Session roles**: WebSocket clients declare `role=producer` or `role=viewer` (undeclared connections default to `legacy`). Producers and legacy clients populate the device directory; viewers receive directory updates and execute runtime stream commands.
- **Host prefix and device groups**: The default prefix `awakelion` (editable in Protocols → Host Prefix) extracts `<hostname>` from `<prefix>/<hostname>/<topic>` across all transports. The top device bar groups hosts into inline Online and Offline sections so disconnected devices remain selectable for reviewing buffered logs and topic snapshots.
- **Shared decoder registry**: All transports share `DecoderRegistry`, which compiles `.proto` files (including `google.protobuf.*`) and `.fbs` files (including cross-file `include` statements) at runtime. It decodes Protobuf, FlatBuffers (standard and size-prefixed buffers), JSON, MessagePack, and UTF-8 text, and emits hex summaries above `256 KiB`.
- **Lightweight resource bounds**: The server caps Tokio workers to `2..=4` threads, skips frame serialization when no viewers are attached, and isolates each session behind a `1024`-frame bounded queue (`1 MiB` max frame). The browser UI batches incoming logs and topics per animation frame, clones only visible log rows, and pauses rendering on hidden tabs.

## Examples

### Configure streams and schemas in the UI

1. Click the top-right settings icon to open the Protocols drawer.
2. Set Host Prefix (for example `my-lab/fleet`) and click Apply. Paths such as `my-lab/fleet/orin-01/imu` resolve to device `orin-01` immediately.
3. Open the Streams tab:
   - Configure Zenoh peers/routers, key expression override, and LAN multicast discovery.
   - Add concurrent UDP (unicast or multicast) and TCP listeners with framing (`auto`, `datagram`, `newline`, `length_prefixed_u32`, `topic_prefix_nul`, `topic_prefix_u16`) and encoding (`auto`, `protobuf`, `flatbuffers`, `json`, `msgpack`, `text`).
4. Open the Protobuf or FlatBuffers tab:
   - Upload one or more `.proto` or `.fbs` files together (batch-compiled for cross-file imports and includes) or click a loaded chip to edit inline.
   - Select a default message type or root table, or add topic glob bindings (for example `**/imu`), and optionally extract an embedded timestamp field.

### Connect WebSocket producers and loggers

```text
ws://<host>:1234/ws?role=producer&client=planner-01&hostname=my-lab/fleet/robot-a&name=Planner
ws://<host>:1234/ws?role=producer&topic=my-lab/fleet/orin-01/imu&encoding=protobuf
ws://<host>:1234/ws?role=producer&topic=my-lab/fleet/orin-01/imu&encoding=flatbuffers
ws://<host>:1234/
```

Handshake headers `X-Awakelion-Hostname` and `X-Hostname` are also accepted. MessagePack and JSON log frames from `awakelion-logger` (`ix-websocket`) or other loggers normalize automatically and receive `SET_LEVEL` as UTF-8 JSON:

```json
{"kind":"control","command":"SET_LEVEL","level":"INFO","target":"robot-a"}
```

### Check server health

```bash
curl http://127.0.0.1:1234/healthz
```

## Troubleshooting

- **Port `1234` reserved on Windows**: Hyper-V, WSL, or Docker Desktop may reserve TCP ranges covering `1234`. Starting without `--port` automatically probes fallback ports (`8080`, `8081`, `18080`, `18081`, or an OS-assigned port) and prints the active URL; pass `--port <PORT>` to bind a fixed port.
- **Verbose server logs**: Run `RUST_LOG=awakelion_viewer=debug,awakelion_server=debug,tower_http=debug ./awakelion-viewer`.
- **Dropped frames**: Inspect `dropped_frames` from `GET /healthz` when a browser tab falls behind high-rate streams.
- **No Zenoh traffic**: Verify Zenoh is enabled in Protocols → Streams, confirm peer/router endpoints (or `ZENOH_CONFIG`), and verify that the key expression matches the publisher.
- **Protobuf or FlatBuffers shown as hex**: Upload all dependent `.proto` or `.fbs` files together in Protocols → Protobuf or Protocols → FlatBuffers and configure a topic binding or default type.

## Next steps

- Review [CHANGELOG.md](CHANGELOG.md) for release history.
- Inspect [.github/workflows/ci.yml](.github/workflows/ci.yml) and [.github/workflows/release.yml](.github/workflows/release.yml) for build and packaging steps.

## Contributing

Run the checks in [.pre-commit-config.yaml](.pre-commit-config.yaml) and [.github/workflows/ci.yml](.github/workflows/ci.yml) before opening a pull request. Pushing a `v*` tag triggers [.github/workflows/release.yml](.github/workflows/release.yml) to build and publish Linux and Windows release archives.

Licensed under the [Apache License 2.0](LICENSE).
