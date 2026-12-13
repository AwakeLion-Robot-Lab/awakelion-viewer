# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [1.1.1] - 2026-12-13

### Added

- In-process FlatBuffers schema compiler and binary decoder (`planus-translation` and `planus-types`) supporting multi-file `.fbs` uploads with `include` resolution, standard and size-prefixed root buffers, tables, structs, enums, vectors, unions, union vectors, default values, `required` field checks, topic glob bindings, and embedded timestamp extraction.
- FlatBuffers ingestion across WebSocket (`?encoding=flatbuffers`), Zenoh, UDP, and TCP (`LengthPrefixedU32` auto-framing), together with `FB` protocol badges on device bubbles, node selectors, and topic cards.
- FlatBuffers schema tab inside the Protocols drawer with `.fbs` batch upload, inline editor, default root table selector, and topic bindings, plus format-label matching in topic search.

### Changed

- Unified Protobuf and FlatBuffers runtime commands (`upsert_schema_files`, `remove_schema_file`, `configure_schema_bindings`) and server-side `SchemaStore<P>` management under `aw_viewer/server/src/decoder/`.
- Boxed `RuntimeStateSnapshot` inside `WireFrame::RuntimeConfig` to reduce `WireFrame` enum size, skipped redundant binary MessagePack decoding when no default binary schema is active, and removed unused protocol methods and duplicated UI group markup.
- Updated `README.md`, `README.zh-CN.md`, and `AGENTS.md` to document FlatBuffers support and current workspace modules.

### Fixed

- Updated the Trunk documentation URL in `README.md` and `README.zh-CN.md` to `https://trunk-rs.github.io/trunk/`.
- Scoped `encoding_hint` media-type matching to the segment before `;` so schema names containing `fbs` or `proto` do not override explicit encoding hints.
- Rendered `FB` and `PB` badges on topic cards when a schema has not been loaded yet, and flushed completed files in batch schema upload if another file fails to read.

## [1.1.0] - 2026-12-07

### Added

- Unified Rust 2024 Cargo workspace (`aw_viewer/protocol`, `aw_viewer/server`, `aw_viewer/viewer`) delivering a single-binary `awakelion-viewer` executable with embedded Leptos WebAssembly assets.
- Multi-protocol ingestion supporting WebSocket (`/ws` and `/`), Zenoh, and concurrent UDP/TCP socket listeners with runtime start, stop, edit, and removal.
- Runtime `.proto` schema compilation (`protox` + `prost-reflect`) supporting multi-file batch uploads, inline editing, default message types, topic glob bindings, and embedded timestamp extraction.
- Live configurable host prefix (`<prefix>/<hostname>/<topic>`), inline Online/Offline grouped device bar with status lamps, slide transitions, protocol badges (`WS`, `ZENOH`, `UDP`, `TCP`, `PB`), hover tooltips on topic (`1t`) and node (`1c`) counters, and `/healthz` health probe.
- Local severity-rank log filtering (`DEBUG` through `FATAL`) paired with upstream `SET_LEVEL` dispatch.
- Frameless animated top-bar controls for English/Simplified Chinese switching, Light/Dark theme switching, and the protocol settings drawer, plus rounded CJK sans-serif font fallbacks.
- Embedded multi-resolution Windows executable icon and version metadata (`aw_viewer/server/build.rs`), automatic fallback port probing when the default port is unavailable, and bounded graceful shutdown across Windows console close and Unix signals.
- Cross-platform GitHub Actions CI and Release workflows producing `linux-x86_64`, `linux-aarch64`, and `windows-x86_64` archives with `SHA256SUMS.txt`.

### Changed

- Replaced the C++ WebSocket relay and Vue 3 frontend with the Rust workspace and single-container Docker Compose setup.
- Enabled size-optimized stripped release builds (`opt-level = "z"`, `strip = true`, `panic = "abort"`), bounded Tokio runtime workers (`2..=4`), zero-encode skipping when no viewers are attached, frame-batched UI updates, visible-window virtual log slicing, and hidden-view render pausing.
- Updated `README.md` and `README.zh-CN.md` with SVG branding, centered headers and badges, and Azure-style Quick Start, Examples, and Troubleshooting sections.

### Fixed

- Synced WebSocket connection status on active frame delivery and transitioned all tracked hosts to Offline on disconnect.
- Clamped virtual log scroll offsets and synced viewport height and font-scaled row height to prevent blank vertical gaps above log entries.

### Removed

- Legacy C++ server (`server/`), Vue 3 frontend (`viewer/`), `xmake.lua`, split server/viewer Dockerfiles, and standalone Nginx configuration.

## [1.0.1] - 2026-08-20

### Changed

- Removed vendored `nlohmann/json.hpp` and refactored the C++ WebSocket server (`server/main.cpp`, `server/websocket_server.*`) and Vue 3 log/topic views.
- Added Nginx static asset routing (`docker/nginx.conf`) and updated Docker Compose container configuration.

## [1.0.0] - 2026-02-10

### Added

- Initial release with C++ WebSocket relay server and Vue 3 viewer for live log streaming, remote log level control, and topic monitoring.

[Unreleased]: https://github.com/AwakeLion-Robot-Lab/awakelion-viewer/compare/v1.1.1...HEAD
[1.1.1]: https://github.com/AwakeLion-Robot-Lab/awakelion-viewer/compare/v1.1.0...v1.1.1
[1.1.0]: https://github.com/AwakeLion-Robot-Lab/awakelion-viewer/compare/v1.0.1...v1.1.0
[1.0.1]: https://github.com/AwakeLion-Robot-Lab/awakelion-viewer/compare/v1.0.0...v1.0.1
[1.0.0]: https://github.com/AwakeLion-Robot-Lab/awakelion-viewer/releases/tag/v1.0.0
