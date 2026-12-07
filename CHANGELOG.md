# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [2.0.0] - 2026-12-07

### Added

- Unified Rust 2024 Cargo workspace (`aw_viewer/protocol`, `aw_viewer/server`, `aw_viewer/viewer`) delivering a single-binary `awakelion-viewer` executable with embedded Leptos WebAssembly assets.
- Multi-protocol ingestion supporting WebSocket (`/ws` and `/`), Zenoh, and concurrent UDP/TCP socket listeners with runtime start, stop, edit, and removal.
- Runtime `.proto` schema compilation (`protox` + `prost-reflect`) supporting multi-file batch uploads, inline editing, default message types, topic glob bindings, and embedded timestamp extraction.
- Live configurable host prefix (`<prefix>/<hostname>/<topic>`), real-time host and protocol bubble bar (`WS`, `ZENOH`, `UDP`, `TCP`, `PB`), and `/healthz` health probe.
- English and Simplified Chinese language switching plus Light and Dark theme switching persisted in `localStorage`.
- Cross-platform GitHub Actions CI and Release workflows producing `linux-x86_64`, `linux-aarch64`, and `windows-x86_64` archives with `SHA256SUMS.txt`.

### Changed

- Replaced the C++ WebSocket relay and Vue 3 frontend with the Rust workspace and single-container Docker Compose setup.
- Updated `README.md` and `README.zh-CN.md` with SVG branding, centered headers and badges, and restructured Linux/Windows Quick Start sections.

### Removed

- Legacy C++ server (`server/`), Vue 3 frontend (`viewer/`), `xmake.lua`, split server/viewer Dockerfiles, and standalone Nginx configuration.

## [1.0.1] - 2026-08-20

### Changed

- Removed vendored `nlohmann/json.hpp` and refactored the C++ WebSocket server (`server/main.cpp`, `server/websocket_server.*`) and Vue 3 log/topic views.
- Added Nginx static asset routing (`docker/nginx.conf`) and updated Docker Compose container configuration.

## [1.0.0] - 2026-02-10

### Added

- Initial release with C++ WebSocket relay server and Vue 3 viewer for live log streaming, remote log level control, and topic monitoring.

[Unreleased]: https://github.com/AwakeLion-Robot-Lab/awakelion-viewer/compare/v2.0.0...HEAD
[2.0.0]: https://github.com/AwakeLion-Robot-Lab/awakelion-viewer/compare/v1.0.1...v2.0.0
[1.0.1]: https://github.com/AwakeLion-Robot-Lab/awakelion-viewer/compare/v1.0.0...v1.0.1
[1.0.0]: https://github.com/AwakeLion-Robot-Lab/awakelion-viewer/releases/tag/v1.0.0
