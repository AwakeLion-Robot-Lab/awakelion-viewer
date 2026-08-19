<script setup>
import { computed, nextTick, onMounted, onUnmounted, ref } from 'vue'
import { decode } from '@msgpack/msgpack'

import {
  appendBoundedLog,
  matchesLogFilter,
  normalizeLogRecord
} from '../lib/log-record.mjs'
import {
  createWebSocketClient,
  resolveWebSocketUrl
} from '../lib/websocket-client.mjs'

const MAX_LOGS = 2000
const MIN_FONT_SIZE = 10
const MAX_FONT_SIZE = 24

const persistedFontSize = Number.parseInt(localStorage.getItem('logViewerFontSize'), 10)
const logs = ref([])
const connectionStatus = ref('disconnected')
const logContainer = ref(null)
const filterText = ref('')
const autoScroll = ref(true)
const selectedLevel = ref('DEBUG')
const fontSize = ref(
  Math.min(MAX_FONT_SIZE, Math.max(MIN_FONT_SIZE, persistedFontSize || 14))
)
let scrollScheduled = false

const isConnected = computed(() => connectionStatus.value === 'connected')
const statusLabel = computed(() => ({
  connected: 'Online',
  connecting: 'Connecting',
  disconnected: 'Offline'
})[connectionStatus.value])
const filteredLogs = computed(() =>
  logs.value.filter(log => matchesLogFilter(log, filterText.value))
)

function scrollToBottom() {
  if (logContainer.value) {
    logContainer.value.scrollTop = logContainer.value.scrollHeight
  }
}

function scheduleScroll() {
  if (!autoScroll.value || scrollScheduled) return
  scrollScheduled = true
  nextTick(() => {
    scrollScheduled = false
    scrollToBottom()
  })
}

function addLog(log) {
  appendBoundedLog(logs.value, log, MAX_LOGS)
  scheduleScroll()
}

function handleMessage(payload) {
  try {
    const value = payload instanceof ArrayBuffer
      ? decode(new Uint8Array(payload))
      : JSON.parse(payload)
    const log = normalizeLogRecord(value)
    if (log) addLog(log)
  } catch {
    // Ignore malformed or unsupported frames from untrusted peers.
  }
}

const client = createWebSocketClient({
  url: resolveWebSocketUrl(import.meta.env.VITE_WEBSOCKET_URL),
  onMessage: handleMessage,
  onStatus: status => {
    connectionStatus.value = status
  }
})

function setLogLevel() {
  client.send(JSON.stringify({
    command: 'SET_LEVEL',
    level: selectedLevel.value
  }))
}

function clearLogs() {
  logs.value.length = 0
}

function refreshConnection() {
  clearLogs()
  client.refresh()
}

function changeFontSize(delta) {
  fontSize.value = Math.min(
    MAX_FONT_SIZE,
    Math.max(MIN_FONT_SIZE, fontSize.value + delta)
  )
  localStorage.setItem('logViewerFontSize', String(fontSize.value))
}

function toggleAutoScroll() {
  autoScroll.value = !autoScroll.value
  if (autoScroll.value) scheduleScroll()
}

function formatTime(timestamp) {
  if (typeof timestamp === 'string') return timestamp

  let milliseconds = Number(timestamp)
  if (!Number.isFinite(milliseconds)) return ''
  if (Math.abs(milliseconds) >= 1e18) milliseconds /= 1e6
  else if (Math.abs(milliseconds) >= 1e15) milliseconds /= 1e3

  const date = new Date(milliseconds)
  if (Number.isNaN(date.getTime())) return ''

  const pad = value => String(value).padStart(2, '0')
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ` +
    `${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(date.getSeconds())}.` +
    `${String(date.getMilliseconds()).padStart(3, '0')}`
}

onMounted(client.start)
onUnmounted(client.stop)
</script>

<template>
  <div class="viewer">
    <header class="header">
      <div class="identity">
        <strong>Awakelion Logs</strong>
        <span class="status-marker" :class="connectionStatus" aria-hidden="true"></span>
        <span class="status-label">{{ statusLabel }}</span>
      </div>

      <div class="toolbar">
        <select
          v-model="selectedLevel"
          class="control level-select"
          title="Set remote log level"
          aria-label="Remote log level"
          @change="setLogLevel"
        >
          <option v-for="level in ['DEBUG', 'INFO', 'NOTICE', 'WARN', 'ERROR', 'FATAL']" :key="level">
            {{ level }}
          </option>
        </select>

        <input
          v-model="filterText"
          class="control filter-input"
          type="search"
          placeholder="Filter logs"
          aria-label="Filter logs"
        />

        <div class="actions">
          <button class="text-button" title="Decrease font size" aria-label="Decrease font size" @click="changeFontSize(-1)">
            A-
          </button>
          <button class="text-button" title="Increase font size" aria-label="Increase font size" @click="changeFontSize(1)">
            A+
          </button>
          <button title="Reconnect" aria-label="Reconnect" @click="refreshConnection">&#8635;</button>
          <button
            :class="{ active: autoScroll }"
            title="Toggle auto-scroll"
            aria-label="Toggle auto-scroll"
            :aria-pressed="autoScroll"
            @click="toggleAutoScroll"
          >
            &#8595;
          </button>
          <button title="Clear logs" aria-label="Clear logs" @click="clearLogs">&#215;</button>
        </div>
      </div>
    </header>

    <main ref="logContainer" class="log-container" :style="{ fontSize: `${fontSize}px` }">
      <div v-if="filteredLogs.length === 0" class="empty-state">
        {{ logs.length === 0 ? (isConnected ? 'Waiting for logs' : statusLabel) : 'No matching logs' }}
      </div>
      <div
        v-for="(log, index) in filteredLogs"
        :key="index"
        class="log-entry"
        :class="log.level?.toLowerCase()"
      >
        <span v-if="log.timestamp" class="timestamp">[{{ formatTime(log.timestamp) }}]</span>
        <span v-if="log.level" class="level">[{{ log.level }}]</span>
        <span v-if="log.tid" class="tid">[TID: {{ log.tid }}]</span>
        <span v-if="log.file_name" class="location">
          [{{ log.file_name }}<template v-if="log.function_name">:{{ log.function_name }}</template><template v-if="log.line">:{{ log.line }}</template>]
        </span>
        <span class="message">{{ log.msg }}</span>
      </div>
    </main>
  </div>
</template>

<style scoped>
.viewer {
  display: flex;
  flex-direction: column;
  width: 100%;
  height: 100%;
  min-height: 0;
  color: #d4d4d4;
  background: #1e1e1e;
}

.header {
  display: flex;
  flex: none;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  min-height: 56px;
  padding: 9px 16px;
  border-bottom: 1px solid #3a3a3a;
  background: #252526;
}

.identity,
.toolbar,
.actions {
  display: flex;
  align-items: center;
}

.identity {
  flex: none;
  gap: 8px;
  white-space: nowrap;
}

.identity strong {
  margin-right: 4px;
  color: #f2f2f2;
  font-size: 14px;
  letter-spacing: 0;
}

.status-marker {
  width: 8px;
  height: 8px;
  border-radius: 50%;
  background: #777;
}

.status-marker.connected {
  background: #4caf50;
}

.status-marker.connecting {
  background: #d6a100;
}

.status-label {
  color: #aaa;
  font-size: 12px;
}

.toolbar {
  justify-content: flex-end;
  gap: 8px;
  min-width: 0;
}

.control,
button {
  height: 34px;
  border: 1px solid #4a4a4a;
  border-radius: 5px;
  color: #e6e6e6;
  background: #303030;
}

.control:focus-visible,
button:focus-visible {
  outline: 2px solid #65a96b;
  outline-offset: 1px;
}

.level-select {
  width: 104px;
  padding: 0 8px;
  cursor: pointer;
}

.filter-input {
  width: min(240px, 28vw);
  min-width: 120px;
  padding: 0 10px;
}

.filter-input::placeholder {
  color: #999;
}

.actions {
  flex: none;
  gap: 4px;
}

button {
  display: grid;
  place-items: center;
  width: 34px;
  padding: 0;
  font-size: 20px;
  line-height: 1;
  cursor: pointer;
}

button:hover {
  border-color: #777;
  background: #3b3b3b;
}

button.active {
  border-color: #57945d;
  color: #86cf8d;
  background: #263b29;
}

.text-button {
  width: 38px;
  font-size: 12px;
  font-weight: 700;
}

.log-container {
  flex: 1;
  min-height: 0;
  overflow: auto;
  padding: 8px 0;
  background: #1e1e1e;
}

.empty-state {
  display: grid;
  height: 100%;
  place-items: center;
  color: #777;
}

.log-entry {
  display: flex;
  align-items: baseline;
  gap: 8px;
  min-height: 24px;
  padding: 3px 16px;
  border-left: 3px solid transparent;
}

.log-entry:hover {
  background: #292929;
}

.timestamp,
.level,
.tid,
.location {
  flex: none;
  font-size: 0.8em;
  white-space: nowrap;
}

.timestamp { color: #929292; }
.level { min-width: 58px; font-weight: 700; text-align: center; }
.tid { color: #70aee8; }
.location { color: #75ad6b; }
.message { min-width: 0; color: #ddd; white-space: pre-wrap; overflow-wrap: anywhere; }

.debug { border-left-color: #bdbdbd; }
.debug .level { color: #ddd; }
.info { border-left-color: #39c5cf; }
.info .level { color: #62d5dc; }
.notice { border-left-color: #5d97e8; }
.notice .level { color: #79aaf0; }
.warn { border-left-color: #d6b92c; }
.warn .level { color: #e1ca58; }
.error { border-left-color: #e15353; background: #2b2020; }
.error .level { color: #f07777; }
.fatal { border-left-color: #cf68b9; background: #2a2028; }
.fatal .level { color: #e48fd1; }

@media (max-width: 760px) {
  .header {
    align-items: stretch;
    flex-direction: column;
  }

  .toolbar {
    justify-content: flex-start;
  }

  .filter-input {
    flex: 1;
    width: auto;
  }

  .log-entry {
    flex-wrap: wrap;
    gap: 4px 8px;
    padding-inline: 10px;
  }

  .message {
    flex-basis: 100%;
    padding-left: 4px;
  }
}

@media (max-width: 520px) {
  .toolbar {
    flex-wrap: wrap;
  }

  .level-select {
    width: 92px;
  }

  .filter-input {
    min-width: calc(100% - 100px);
  }

  .actions {
    width: 100%;
  }
}
</style>
