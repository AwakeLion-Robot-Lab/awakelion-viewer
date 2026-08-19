export function resolveWebSocketUrl(configuredUrl, pageLocation = globalThis.location) {
  const url = new URL(configuredUrl?.trim() || '/ws', pageLocation.href)

  if (url.protocol === 'http:') url.protocol = 'ws:'
  else if (url.protocol === 'https:') url.protocol = 'wss:'
  else if (url.protocol !== 'ws:' && url.protocol !== 'wss:') {
    throw new TypeError(`Unsupported WebSocket protocol: ${url.protocol}`)
  }

  return url.href
}

export function createWebSocketClient({
  url,
  onMessage,
  onStatus,
  reconnectDelayMs = 1000,
  WebSocketImpl = globalThis.WebSocket,
  setTimeoutImpl = globalThis.setTimeout,
  clearTimeoutImpl = globalThis.clearTimeout
}) {
  let generation = 0
  let reconnectTimer = null
  let socket = null
  let stopped = true

  const clearReconnect = () => {
    if (reconnectTimer === null) return
    clearTimeoutImpl(reconnectTimer)
    reconnectTimer = null
  }

  const detach = current => {
    current.onopen = null
    current.onmessage = null
    current.onerror = null
    current.onclose = null
  }

  const closeCurrent = () => {
    if (!socket) return
    const current = socket
    socket = null
    generation += 1
    detach(current)
    if (current.readyState !== WebSocketImpl.CLOSED) current.close()
  }

  const scheduleReconnect = connect => {
    if (stopped || reconnectTimer !== null) return
    reconnectTimer = setTimeoutImpl(() => {
      reconnectTimer = null
      connect()
    }, reconnectDelayMs)
  }

  const connect = () => {
    if (stopped) return
    clearReconnect()

    const currentGeneration = ++generation
    onStatus('connecting')

    let current
    try {
      current = new WebSocketImpl(url)
    } catch {
      onStatus('disconnected')
      scheduleReconnect(connect)
      return
    }

    socket = current
    current.binaryType = 'arraybuffer'

    const disconnect = () => {
      if (stopped || currentGeneration !== generation) return
      detach(current)
      if (socket === current) socket = null
      onStatus('disconnected')
      scheduleReconnect(connect)
    }

    current.onopen = () => {
      if (currentGeneration === generation) onStatus('connected')
    }
    current.onmessage = event => {
      if (currentGeneration === generation) onMessage(event.data)
    }
    current.onerror = () => {
      current.close()
      disconnect()
    }
    current.onclose = disconnect
  }

  return {
    start() {
      if (!stopped) return
      stopped = false
      connect()
    },
    refresh() {
      stopped = false
      clearReconnect()
      closeCurrent()
      connect()
    },
    stop() {
      stopped = true
      clearReconnect()
      closeCurrent()
    },
    send(payload) {
      if (!socket || socket.readyState !== WebSocketImpl.OPEN) return false
      socket.send(payload)
      return true
    }
  }
}
