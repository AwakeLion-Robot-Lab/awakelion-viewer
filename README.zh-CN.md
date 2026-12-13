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
    <a href="README.md">English</a> | 简体中文
  </p>
  <p>
    <a href="https://github.com/AwakeLion-Robot-Lab/awakelion-viewer/releases">Releases</a> |
    <a href="CHANGELOG.md">更新日志</a> |
    <a href="aw_viewer/">源码目录</a> |
    <a href="docker-compose.yml">Docker Compose</a> |
    <a href="LICENSE">许可证</a>
  </p>
</div>

Awakelion Viewer 是使用 Rust 2024 编写的实时日志与话题观测工具，把多协议中继（WebSocket、Zenoh、UDP、TCP）、进程内 Protobuf 与 FlatBuffers 编译解码器以及内嵌 WebAssembly 界面打包为单个可执行文件。

使用 Awakelion Viewer 可以：

- 按主机、节点、关键字和最低日志级别（`DEBUG` 至 `FATAL`）实时筛选多台机器人节点的日志，并向远端节点下发 `SET_LEVEL` 控制指令。
- 观测 WebSocket、Zenoh、UDP 和 TCP 的实时话题与发布频率，在顶部在线/离线分组设备栏查看协议徽标（`WS`、`ZENOH`、`UDP`、`TCP`、`PB`、`FB`）与计数标识（`1t` 表示 1 个话题，`1c` 表示 1 个连接节点）。
- 在网页抽屉中实时修改设备前缀（`<prefix>/<hostname>/<topic>`）、管理数据流监听，并上传编译 `.proto` 与 `.fbs` 文件配置话题类型绑定。
- 在顶栏切换中英文界面与深浅色主题。

## 快速开始

### 运行（Linux / Windows）

从 [GitHub Releases](https://github.com/AwakeLion-Robot-Lab/awakelion-viewer/releases) 下载对应平台压缩包（`linux-x86_64`、`linux-aarch64` 或 `windows-x86_64`）并解压：

- **Linux**：运行 `./awakelion-viewer`（或指定地址 `./awakelion-viewer --host 0.0.0.0 --port 1234`）。
- **Windows**：双击 `awakelion-viewer.exe`，或在 PowerShell 中运行 `.\awakelion-viewer.exe`。

服务启动后会在终端打印实际访问地址（`url=http://127.0.0.1:<port>`），用浏览器打开即可使用；按 `Ctrl+C` 或关闭控制台窗口可停止服务。若要连接其他中继服务器，在页面地址后附加 `?ws=ws://<host>:<port>/ws`。

### 构建（Linux / Windows）

源码构建需要 Rust 2024、`wasm32-unknown-unknown` 编译目标和 [Trunk](https://trunk-rs.github.io/trunk/)：

```bash
rustup target add wasm32-unknown-unknown
cargo install --locked trunk
```

先构建 WebAssembly 前端，再编译单二进制服务端：

```bash
cd aw_viewer/viewer
trunk build --release
cd ../..
cargo build --locked --release -p awakelion-server --bin awakelion-viewer
```

产物生成在 `./target/release/awakelion-viewer`（Linux）或 `.\target\release\awakelion-viewer.exe`（Windows）。

### Docker Compose

```bash
docker compose up --build
```

容器暴露 `1234` 端口（同时映射 `5173:1234`）。浏览器访问 `http://localhost:1234`，WebSocket 生产者连接 `ws://localhost:1234/ws`。

### 配置参数

命令行参数控制 HTTP 与 WebSocket 监听地址；设备前缀、Zenoh、UDP/TCP 数据流以及 Protobuf / FlatBuffers 模式文件均在网页右上角的设置抽屉中实时配置。

| 参数                | 环境变量         | 默认值    | 说明                                                            |
| ------------------- | ---------------- | --------- | --------------------------------------------------------------- |
| `-H, --host <HOST>` | `AWAKELION_HOST` | `0.0.0.0` | 监听 IP 地址。                                                  |
| `-p, --port <PORT>` | `AWAKELION_PORT` | `1234`    | 监听 TCP 端口（`1..=65535`）；未指定且 `1234` 不可用时自动切换端口。 |

## 核心概念

| Crate                  | 路径                                     | 职责                                                                                                                                                     |
| ---------------------- | ---------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `awakelion-protocol`   | [aw_viewer/protocol](aw_viewer/protocol) | JSON / MessagePack 编解码、日志字段整理与级别排序、`host_prefix` 提取、运行时数据流与模式配置模型、环形日志缓冲与话题追踪。                               |
| `awakelion-server`     | [aw_viewer/server](aw_viewer/server)     | 限制工作线程数量的 `tokio` / `axum` 中继服务、Zenoh 与 UDP/TCP 数据流管理、Protobuf（`protox` + `prost-reflect`）与 FlatBuffers（`planus-translation`）解码器、`/healthz` 与静态资源服务。 |
| `awakelion-viewer-web` | [aw_viewer/viewer](aw_viewer/viewer)     | Leptos WebAssembly 前端，包含在线/离线分组设备栏、按帧合批虚拟滚动日志与话题视图，以及协议设置抽屉。                                                     |

- **会话角色**：WebSocket 连接可通过 `role=producer` 或 `role=viewer` 声明角色，未声明时归为 `legacy`。`producer` 与 `legacy` 会出现在设备目录中；仅 `viewer` 接收目录更新并执行运行时配置命令。
- **设备前缀与在线/离线分组**：默认前缀为 `awakelion`（可在协议设置 → 设备前缀修改并即时生效），跨协议剥离 `<prefix>/<hostname>/<topic>` 提取设备名。顶部设备栏直接平铺展示「在线」与「离线」两组，设备上下线时以轻量平移动效切换分组，离线设备仍可点击查看历史日志与最后话题快照。
- **共享解码注册表**：全部传输协议共用 `DecoderRegistry`，在运行时编译 `.proto` 文件（含 `google.protobuf.*` 标准类型）与 `.fbs` 文件（含跨文件 `include` 依赖），支持 Protobuf、FlatBuffers（标准格式与带长度前缀格式）、JSON、MessagePack 与 UTF-8 文本解码，对超过 `256 KiB` 的二进制负载输出十六进制摘要。
- **轻量化运行约束**：服务端将 Tokio 工作线程上限控制在 `2..=4`，无前端订阅时跳过转发编码，并为每个会话配置 `1024` 帧有界队列（单帧上限 `1 MiB`）。前端按浏览器刷新帧合批写入日志与话题，仅克隆可视区域内的日志行，切换到另一视图时暂停隐藏视图渲染。

## 使用示例

### 在界面中配置数据流与协议定义

1. 点击顶栏右上角设置图标打开「协议设置」抽屉。
2. 在「设备前缀」填写前缀（例如 `my-lab/fleet`）并点击「应用」，`my-lab/fleet/orin-01/imu` 等路径会立刻解析出设备 `orin-01`。
3. 打开「数据流」标签页：
   - 配置 Zenoh 节点地址、订阅路径覆盖与局域网自动发现。
   - 添加并发 UDP（单播或组播）与 TCP 监听流，按需选择拆包方式（`auto`、`datagram`、`newline`、`length_prefixed_u32`、`topic_prefix_nul`、`topic_prefix_u16`）和编码格式（`auto`、`protobuf`、`flatbuffers`、`json`、`msgpack`、`text`）。
4. 打开「Protobuf」或「FlatBuffers」标签页：
   - 一次上传一个或多个 `.proto` 或 `.fbs` 文件（跨文件 `import` 与 `include` 同批编译），点击已加载的文件标签可回填编辑。
   - 选择默认消息类型或默认根表类型，也可配置话题通配符绑定（例如 `**/imu`），并按需提取消息内时间戳字段。

### 接入 WebSocket 生产者与日志客户端

```text
ws://<host>:1234/ws?role=producer&client=planner-01&hostname=my-lab/fleet/robot-a&name=Planner
ws://<host>:1234/ws?role=producer&topic=my-lab/fleet/orin-01/imu&encoding=protobuf
ws://<host>:1234/ws?role=producer&topic=my-lab/fleet/orin-01/imu&encoding=flatbuffers
ws://<host>:1234/
```

握手请求头支持 `X-Awakelion-Hostname` 与 `X-Hostname`。来自 `awakelion-logger`（`ix-websocket`）或其他日志客户端的 MessagePack 与 JSON 帧会自动统一常见字段别名，并以 UTF-8 JSON 文本帧接收 `SET_LEVEL` 指令：

```json
{"kind":"control","command":"SET_LEVEL","level":"INFO","target":"robot-a"}
```

### 查看服务健康状态

```bash
curl http://127.0.0.1:1234/healthz
```

## 故障排查

- **Windows 下默认 `1234` 端口被保留**：Hyper-V、WSL 或 Docker Desktop 可能保留包含 `1234` 的 TCP 端口段。未指定 `--port` 时程序会自动探测可用端口（`8080`、`8081`、`18080`、`18081` 或系统分配端口）并打印实际访问地址；传入 `--port <PORT>` 可指定固定端口。
- **开启调试日志**：运行 `RUST_LOG=awakelion_viewer=debug,awakelion_server=debug,tower_http=debug ./awakelion-viewer`。
- **界面丢帧**：请求 `GET /healthz` 查看 `dropped_frames`，排查是否存在慢消费浏览器标签页。
- **收不到 Zenoh 数据**：在协议设置 → 数据流确认 Zenoh 已启用、节点地址（或 `ZENOH_CONFIG`）正确，且订阅路径与发布端一致。
- **Protobuf 或 FlatBuffers 只显示十六进制摘要**：在协议设置 → Protobuf 或 FlatBuffers 一次上传全部依赖的 `.proto` 或 `.fbs` 文件，并设置话题类型绑定或默认类型。

## 下一步

- 查看 [CHANGELOG.md](CHANGELOG.md) 了解版本变更历史。
- 查看 [.github/workflows/ci.yml](.github/workflows/ci.yml) 与 [.github/workflows/release.yml](.github/workflows/release.yml) 了解构建与打包流程。

## 参与贡献

提交 Pull Request 前，请按 [.pre-commit-config.yaml](.pre-commit-config.yaml) 与 [.github/workflows/ci.yml](.github/workflows/ci.yml) 完成格式检查、Clippy 与发布构建。推送 `v*` 标签会触发 [.github/workflows/release.yml](.github/workflows/release.yml) 构建并发布 Linux 与 Windows 预编译包。

本项目采用 [Apache License 2.0](LICENSE) 许可证。
