# AwakeLion Viewer

A minimalist Vue.js log viewer for AwakeLion Logger.

## Setup

1. Install dependencies:
   ```sh
   npm ci
   ```

2. Run the development server:
   ```sh
   npm run dev
   ```

## Configuration

The viewer connects through the same-origin `/ws` endpoint. During development,
Vite proxies it to `ws://127.0.0.1:1234`; set `VITE_WS_PROXY_TARGET` to change
that proxy target. Set `VITE_WEBSOCKET_URL` only when the browser must connect
directly to a different WebSocket endpoint.
