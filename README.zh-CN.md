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
    <a href="https://github.com/AwakeLion-Robot-Lab/awakelion-viewer/releases">Releases</a> ·
    <a href="CHANGELOG.md">更新日志</a> ·
    <a href="aw_viewer/">源码目录</a> ·
    <a href="docker-compose.yml">Docker Compose</a> ·
    <a href=".github/workflows/ci.yml">CI 配置</a> ·
    <a href="LICENSE">许可证</a>
  </p>
</div>

Awakelion Viewer 是用 Rust 编写的实时日志与Topic监测工具，将多协议中继（WebSocket、Zenoh、UDP、TCP）、运行时 Protobuf 编译解码器与内嵌 WebAssembly 界面打包为单个可执行文件。

使用 Awakelion Viewer 可以：

- 汇聚并过滤多台机器人节点的日志，通过虚拟滚动浏览历史记录，并向远端节点发送日志级别控制指令。
- 观测 WebSocket、Zenoh、UDP 和 TCP 的实时主题与发布频率，在顶部气泡栏按主机名查看在线设备和协议徽标（`WS`、`ZENOH`、`UDP`、`TCP`、`PB`）。
- 在网页界面中实时修改主机前缀（`<prefix>/<hostname>/<topic>`）、启停或编辑传输监听流，并上传编译 `.proto` 文件配置主题类型绑定。
- 在 Linux 或 Windows 上直接接入 `awakelion-logger` 以及其他 JSON、MessagePack、纯文本或 Protobuf 生产者。

## 快速开始

### 运行（Linux / Windows）

从 [GitHub Releases](https://github.com/AwakeLion-Robot-Lab/awakelion-viewer/releases) 下载对应平台压缩包（`linux-x86_64`、`linux-aarch64` 或 `windows-x86_64`），解压后直接运行：

- **Linux**：`./awakelion-viewer --host 0.0.0.0 --port 1234`
- **Windows（PowerShell）**：`.\awakelion-viewer.exe --host 0.0.0.0 --port 1234`

打开浏览器访问 `http://127.0.0.1:1234`。连接其他中继地址时，在页面 URL 后附加 `?ws=ws://<host>:<port>/ws`。

### 构建（Linux / Windows）

构建需要 Rust 2024 工具链、`wasm32-unknown-unknown` 编译目标与 [Trunk](https://trunkrs.dev/)。服务端在编译期内嵌前端静态资源（`rust-embed`），并在进程内直接编译 `.proto` 源码（`protox`），生成的可执行文件可在对应系统直接运行。

1. 安装 WebAssembly 目标和 Trunk：

   ```bash
   rustup target add wasm32-unknown-unknown
   cargo install --locked trunk
   ```
2. 构建 WebAssembly 前端资源：

   ```bash
   cd aw_viewer/viewer
   trunk build --release
   ```
3. 在仓库根目录编译单个可执行文件：

   ```bash
   cd ../..
   cargo build --release -p awakelion-server --bin awakelion-viewer
   ```

编译产物位于 `./target/release/awakelion-viewer`（Linux）或 `.\target\release\awakelion-viewer.exe`（Windows）。

### Docker Compose

```bash
docker compose up --build
```

容器暴露 `1234` 端口（同时映射 `5173:1234`）。访问 `http://localhost:1234` 打开界面，WebSocket 生产者连接至 `ws://localhost:1234/ws`。

### 启动参数与环境变量

命令行参数用于配置 HTTP 和 WebSocket 监听地址。主机前缀、Zenoh、UDP/TCP 监听流及 Protobuf 协议均在界面右上角 **Protocols** 面板中配置。

| 参数                | 环境变量         | 默认值    | 说明                           |
| ------------------- | ---------------- | --------- | ------------------------------ |
| `-H, --host <HOST>` | `AWAKELION_HOST` | `0.0.0.0` | 监听 IP 地址。                 |
| `-p, --port <PORT>` | `AWAKELION_PORT` | `1234`    | 监听 TCP 端口（`1..=65535`）。 |

## 核心概念

### 模块划分

| Crate                  | 路径                                     | 职责                                                                                                                                                                                                                        |
| ---------------------- | ---------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `awakelion-protocol`   | [aw_viewer/protocol](aw_viewer/protocol) | JSON 与 MessagePack `WireFrame` 编解码、`LogLevel` 与 `LogRecord` 归一、`host_prefix` 提取、运行时流与 Protobuf 模型、`HostDeviceSummary` 聚合、`LogRingBuffer`、`VirtualWindow`、`TopicTracker` 及 WebSocket 地址解析。    |
| `awakelion-server`     | [aw_viewer/server](aw_viewer/server)     | 基于 `tokio`、`axum`、`dashmap`、`clap`、`zenoh`、`protox`、`prost-reflect` 和 `rust-embed` 的单二进制服务，提供 WebSocket、Zenoh、UDP、TCP 流管理、动态 Protobuf 解码、每会话背压隔离、`/healthz` 探活和内嵌静态资源服务。 |
| `awakelion-viewer-web` | [aw_viewer/viewer](aw_viewer/viewer)     | 基于 Leptos CSR 与 Trunk 构建的 WebAssembly 前端，提供自动重连传输层、全局实时主机与协议气泡栏、**协议设置**抽屉面板、虚拟滚动日志与主题视图。                                                      |

### 会话角色、主机前缀与背压策略

- **会话角色**：WebSocket 连接可通过 `role=producer` 或 `role=viewer` 声明角色，未声明时归为 `legacy`。`producer` 和 `legacy` 会显示在在线目录中；`viewer` 接收目录更新、日志、主题样本和运行时状态，且仅 `viewer` 可执行流管理与协议配置命令。
- **主机前缀与实时气泡**：默认主机前缀为 `awakelion`，可在 **Protocols → Host Prefix** 修改并立即生效。符合 `<prefix>/<hostname>/<topic>` 或携带前缀主机字段的 WebSocket、Zenoh、UDP、TCP 数据会剥离前缀并提取 `<hostname>`，顶部气泡栏实时展示主机名、传输徽标（`WS`、`ZENOH`、`UDP`、`TCP`）及 Protobuf 徽标（`PB`）。
- **共享解码注册表**：WebSocket、Zenoh、UDP 和 TCP 共用 `DecoderRegistry`，在运行时编译 `.proto`（含 `google.protobuf.*` 标准类型），支持 Protobuf、JSON、MessagePack 与 UTF-8 文本解码，对超过 `256 KiB` 的二进制负载输出十六进制摘要。
- **每会话背压隔离**：每个会话持有独立的有界发送队列（容量 `1024` 帧，单帧上限 `1 MiB`）。慢消费客户端队满时，服务端丢弃发往该会话的新帧并计入 `dropped_frames`，不影响其他连接。

## 使用示例

### 在界面中配置主机前缀、Zenoh、Socket 与 Protobuf

1. 点击顶栏右侧 **Protocols** 按钮。
2. 在 **Host Prefix** 输入前缀（如 `my-lab/fleet`）并点击 **Apply**。`my-lab/fleet/orin-01/imu` 等键名或主题会立即解析出主机名 `orin-01`，并实时刷新顶部设备气泡。
3. 切换到 **数据流（Streams）** 标签页：
   - 配置 **Zenoh**（可选节点地址、订阅路径，留空时跟随 `<prefix>/**`、以及局域网自动发现开关）。
   - 添加并发 **UDP**（单播或组播）与 **TCP** 监听流，按需选择拆包方式（`auto`、`datagram`、`newline`、`length_prefixed_u32`、`topic_prefix_nul`、`topic_prefix_u16`）和数据格式（`auto`、`protobuf`、`json`、`msgpack`、`text`），支持运行时启停、编辑或删除。
4. 切换到 **Protobuf** 标签页：
   - 一次选择上传一个或多个 `.proto` 文件，跨文件 `import` 会在同一批次内编译；点击已加载的文件标签可回填源码编辑。
   - 设置默认消息类型，或添加主题通配符绑定（如 `**/imu`），并可开启内置时间戳字段提取。

### 接入 WebSocket 生产者与日志客户端

```text
ws://<host>:1234/ws?role=producer&client=planner-01&hostname=my-lab/fleet/robot-a&name=Planner
ws://<host>:1234/ws?role=producer&topic=my-lab/fleet/orin-01/imu&encoding=protobuf
ws://<host>:1234/
```

握手请求头支持 `X-Awakelion-Hostname` 与 `X-Hostname`。来自 `awakelion-logger`（`ix-websocket`）或其他日志客户端的裸 MessagePack 帧和 JSON 文本帧会自动归一常见字段别名（`msg`/`message`、`level`/`lvl`/`severity`、`timestamp`/`ts`/`time`、`tid`/`thread_id`/`thread`、`file_name`/`file`、`function_name`/`function`/`func`、`client_id`/`logger`/`node`、`hostname`/`host`）。`SET_LEVEL` 控制指令以 UTF-8 JSON 文本帧下发：

```json
{"kind":"control","command":"SET_LEVEL","level":"INFO","target":"robot-a"}
```

配置默认 Protobuf 消息类型后，非 MessagePack 协议帧的普通二进制 WebSocket 负载也会通过 Protobuf 解码器解析。

### 查看服务健康状态

```bash
curl http://127.0.0.1:1234/healthz
```

返回示例：

```json
{
  "status": "ok",
  "host_prefix": "awakelion",
  "total_sessions": 4,
  "producers": 2,
  "viewers": 1,
  "legacy": 0,
  "zenoh_sessions": 1,
  "udp_sessions": 1,
  "tcp_sessions": 0,
  "dropped_frames": 0
}
```

## 下一步

- 查看 [CHANGELOG.md](CHANGELOG.md) 了解版本演进与变更记录。
- 查看 [.github/workflows/ci.yml](.github/workflows/ci.yml) 了解格式化、Clippy 与发布构建命令。

## 参与贡献

提交 Pull Request 前，请按 [.pre-commit-config.yaml](.pre-commit-config.yaml) 与 [.github/workflows/ci.yml](.github/workflows/ci.yml) 中的要求完成检查。

本项目采用 [Apache License 2.0](LICENSE) 许可证。
