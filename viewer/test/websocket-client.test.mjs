import assert from 'node:assert/strict'
import test from 'node:test'

import {
  createWebSocketClient,
  resolveWebSocketUrl
} from '../src/lib/websocket-client.mjs'

class FakeSocket {
  static CONNECTING = 0
  static OPEN = 1
  static CLOSED = 3
  static instances = []

  constructor(url) {
    this.url = url
    this.readyState = FakeSocket.CONNECTING
    this.sent = []
    this.closeCount = 0
    FakeSocket.instances.push(this)
  }

  emitOpen() {
    this.readyState = FakeSocket.OPEN
    this.onopen?.()
  }

  emitClose() {
    this.readyState = FakeSocket.CLOSED
    this.onclose?.()
  }

  emitMessage(data) {
    this.onmessage?.({ data })
  }

  send(payload) {
    this.sent.push(payload)
  }

  close() {
    this.closeCount += 1
    this.readyState = FakeSocket.CLOSED
  }
}

function createFakeTimers() {
  let nextId = 1
  const tasks = new Map()

  return {
    set(callback, delay) {
      const id = nextId++
      tasks.set(id, { callback, delay })
      return id
    },
    clear(id) {
      tasks.delete(id)
    },
    runNext() {
      const entry = tasks.entries().next().value
      assert.ok(entry, 'expected a scheduled reconnect')
      const [id, task] = entry
      tasks.delete(id)
      task.callback()
    },
    get size() {
      return tasks.size
    },
    get nextDelay() {
      return tasks.values().next().value?.delay
    }
  }
}

function createClient(overrides = {}) {
  const timers = createFakeTimers()
  const statuses = []
  const messages = []
  const client = createWebSocketClient({
    url: 'ws://viewer.test/ws',
    WebSocketImpl: FakeSocket,
    reconnectDelayMs: 250,
    setTimeoutImpl: timers.set,
    clearTimeoutImpl: timers.clear,
    onStatus: status => statuses.push(status),
    onMessage: message => messages.push(message),
    ...overrides
  })

  return { client, messages, statuses, timers }
}

test.beforeEach(() => {
  FakeSocket.instances = []
})

test('derives a same-origin websocket endpoint for HTTP and HTTPS pages', () => {
  assert.equal(
    resolveWebSocketUrl('', { href: 'http://robot.local:5173/logs', protocol: 'http:' }),
    'ws://robot.local:5173/ws'
  )
  assert.equal(
    resolveWebSocketUrl('', { href: 'https://robot.local/logs', protocol: 'https:' }),
    'wss://robot.local/ws'
  )
})

test('uses an explicitly configured websocket endpoint', () => {
  assert.equal(
    resolveWebSocketUrl('ws://10.0.0.8:1234', {
      href: 'http://robot.local/',
      protocol: 'http:'
    }),
    'ws://10.0.0.8:1234/'
  )
})

test('reconnects after an unexpected close', () => {
  const { client, statuses, timers } = createClient()

  client.start()
  const first = FakeSocket.instances[0]
  first.emitOpen()
  first.emitClose()

  assert.deepEqual(statuses, ['connecting', 'connected', 'disconnected'])
  assert.equal(timers.size, 1)
  assert.equal(timers.nextDelay, 250)

  timers.runNext()

  assert.equal(FakeSocket.instances.length, 2)
  assert.equal(statuses.at(-1), 'connecting')
})

test('stop cancels a pending reconnect', () => {
  const { client, timers } = createClient()

  client.start()
  FakeSocket.instances[0].emitClose()
  client.stop()

  assert.equal(timers.size, 0)
  assert.equal(FakeSocket.instances.length, 1)
})

test('refresh replaces the socket without letting stale callbacks reconnect', () => {
  const { client, timers } = createClient()

  client.start()
  const first = FakeSocket.instances[0]
  first.emitOpen()
  client.refresh()

  assert.equal(first.closeCount, 1)
  assert.equal(FakeSocket.instances.length, 2)
  assert.equal(timers.size, 0)

  first.emitClose()
  assert.equal(timers.size, 0)
})

test('send succeeds only while the current socket is open', () => {
  const { client } = createClient()

  client.start()
  const socket = FakeSocket.instances[0]
  assert.equal(client.send('before-open'), false)

  socket.emitOpen()
  assert.equal(client.send('SET_LEVEL'), true)
  assert.deepEqual(socket.sent, ['SET_LEVEL'])
})
