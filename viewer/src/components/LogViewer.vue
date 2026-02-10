<script setup>
import { ref, onMounted, onUnmounted, nextTick, computed } from 'vue'
import { decode } from '@msgpack/msgpack'

const logs = ref([])
const isConnected = ref(false)
const logContainer = ref(null)
const filterText = ref('')
const autoScroll = ref(true)
const selectedLevel = ref('DEBUG')
const toast = ref({ show: false, message: '', type: 'info' })
const fontSize = ref(parseInt(localStorage.getItem('logViewerFontSize')) || 14)
let socket = null

const showToast = (msg, type = 'info') => {
  toast.value = { show: true, message: msg, type }
  setTimeout(() => {
    toast.value.show = false
  }, 3000)
}

const connect = () => {
  // Connect to the C++ WebSocket server
  socket = new WebSocket('ws://127.0.0.1:1234')
  socket.binaryType = 'arraybuffer'

  socket.onopen = () => {
    isConnected.value = true
    addLog({
      type: 'system',
      level: 'NOTICE',
      tid: 'SYSTEM',
      timestamp: Date.now(),
      msg: 'Connected to AwakeLion Logger Server'
    })
  }

  socket.onmessage = (event) => {
    try {
      let data
      if (event.data instanceof ArrayBuffer) {
        data = decode(new Uint8Array(event.data))
      } else {
        data = JSON.parse(event.data)
      }
      addLog({ type: 'log', ...data })
    } catch (e) {
      addLog({
        type: 'raw',
        level: 'ERROR',
        tid: 'SYSTEM',
        timestamp: Date.now(),
        msg: typeof event.data === 'string' ? event.data : 'Binary data received'
      })
    }
  }

  socket.onclose = () => {
    isConnected.value = false
    addLog({
      type: 'system',
      level: 'NOTICE',
      tid: 'SYSTEM',
      timestamp: Date.now(),
      msg: 'Disconnected from server'
    })
  }

  socket.onerror = (error) => {
    console.error('WebSocket error:', error)
    addLog({
      type: 'error',
      level: 'ERROR',
      tid: 'SYSTEM',
      timestamp: Date.now(),
      msg: 'WebSocket error occurred'
    })
  }
}

const setLogLevel = () => {
  if (!socket || socket.readyState !== WebSocket.OPEN) return

  const cmd = {
    command: "SET_LEVEL",
    level: selectedLevel.value
  }
  socket.send(JSON.stringify(cmd))
  showToast(`Requesting to set log level to ${selectedLevel.value}...`, 'info')
}

const addLog = (log) => {
  logs.value.push(log)

  if (autoScroll.value) {
    nextTick(() => {
      scrollToBottom()
    })
  }
}

const scrollToBottom = () => {
  if (logContainer.value) {
    logContainer.value.scrollTop = logContainer.value.scrollHeight
  }
}

const clearLogs = () => {
  logs.value = []
}

const refreshConnection = () => {
  if (socket) {
    socket.close()
  }
  clearLogs()
  // Small delay to ensure socket is closed before reconnecting
  setTimeout(() => {
    connect()
    showToast('Refreshing connection...', 'info')
  }, 100)
}

const increaseFontSize = () => {
  if (fontSize.value < 24) {
    fontSize.value += 1
    localStorage.setItem('logViewerFontSize', fontSize.value)
  }
}

const decreaseFontSize = () => {
  if (fontSize.value > 10) {
    fontSize.value -= 1
    localStorage.setItem('logViewerFontSize', fontSize.value)
  }
}

const toggleAutoScroll = () => {
  autoScroll.value = !autoScroll.value
  if (autoScroll.value) scrollToBottom()
}

const filteredLogs = computed(() => {
  if (!filterText.value) return logs.value
  const lowerFilter = filterText.value.toLowerCase()
  return logs.value.filter(log => {
    return (log.msg && log.msg.toLowerCase().includes(lowerFilter)) ||
           (log.level && log.level.toLowerCase().includes(lowerFilter)) ||
           (log.file_name && log.file_name.toLowerCase().includes(lowerFilter)) ||
           (log.function_name && log.function_name.toLowerCase().includes(lowerFilter))
  })
})

// Helper to format timestamp
const formatTime = (ts) => {
  if (!ts) return ''
  // If ts is already a formatted string (from backend), return it directly
  if (typeof ts === 'string') return ts

  let ms = ts
  if (ts > 1000000000000000000) ms = ts / 1000000
  else if (ts > 1000000000000000) ms = ts / 1000

  const date = new Date(Number(ms))
  const y = date.getFullYear()
  const m = String(date.getMonth() + 1).padStart(2, '0')
  const d = String(date.getDate()).padStart(2, '0')
  const h = String(date.getHours()).padStart(2, '0')
  const min = String(date.getMinutes()).padStart(2, '0')
  const s = String(date.getSeconds()).padStart(2, '0')
  const msStr = String(Math.floor(ms % 1000)).padStart(3, '0')

  return `${y}-${m}-${d} ${h}:${min}:${s}.${msStr}`
}

onMounted(() => {
  connect()
})

onUnmounted(() => {
  if (socket) socket.close()
})
</script>

<template>
  <div class="viewer">
    <header class="header">
      <div class="status-indicator">
        <span class="status-marker" :class="{ online: isConnected }"></span>
        <span class="status-label">{{ isConnected ? 'CLIENT ONLINE' : 'CLIENT OFFLINE' }}</span>
      </div>

      <div class="controls">
        <div class="level-selector-wrapper">
          <select v-model="selectedLevel" @change="setLogLevel" class="level-select" title="Set Remote Log Level">
            <option value="DEBUG">DEBUG</option>
            <option value="INFO">INFO</option>
            <option value="NOTICE">NOTICE</option>
            <option value="WARN">WARN</option>
            <option value="ERROR">ERROR</option>
            <option value="FATAL">FATAL</option>
          </select>
          <div class="select-arrow">
            <svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="6 9 12 15 18 9"></polyline></svg>
          </div>
        </div>

        <div class="search-box">
          <span class="search-icon">
            <svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="11" cy="11" r="8"></circle><line x1="21" y1="21" x2="16.65" y2="16.65"></line></svg>
          </span>
          <input
            v-model="filterText"
            type="text"
            placeholder="Filter logs..."
            class="filter-input"
          />
        </div>

        <div class="actions">
          <div class="font-controls">
            <button @click="increaseFontSize" class="action-btn mini" title="Increase Font Size">A+</button>
            <button @click="decreaseFontSize" class="action-btn mini" title="Decrease Font Size">A-</button>
          </div>
          <button
            @click="refreshConnection"
            class="action-btn"
            title="Refresh Connection"
          >
            <svg xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M23 4v6h-6"></path><path d="M1 20v-6h6"></path><path d="M3.51 9a9 9 0 0 1 14.85-3.36L23 10M1 14l4.64 4.36A9 9 0 0 0 20.49 15"></path></svg>
          </button>
          <button
            @click="toggleAutoScroll"
            class="action-btn"
            :class="{ active: autoScroll }"
            title="Auto Scroll"
          >
            <svg xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="12" y1="5" x2="12" y2="19"></line><polyline points="19 12 12 19 5 12"></polyline></svg>
          </button>
          <button @click="clearLogs" class="action-btn" title="Clear Logs">
            <svg xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="3 6 5 6 21 6"></polyline><path d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6m3 0V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"></path><line x1="10" y1="11" x2="10" y2="17"></line><line x1="14" y1="11" x2="14" y2="17"></line></svg>
          </button>
        </div>
      </div>
    </header>

    <div class="log-container" ref="logContainer" :style="{ fontSize: fontSize + 'px' }">
      <div v-if="logs.length === 0" class="empty-state">
        Waiting for logs...
      </div>
      <div
        v-for="(log, index) in filteredLogs"
        :key="index"
        class="log-entry"
        :class="log.level ? log.level.toLowerCase() : log.type"
      >
        <span v-if="log.timestamp" class="timestamp">[{{ formatTime(log.timestamp) }}]</span>
        <span v-if="log.level" class="level">[{{ log.level }}]</span>
        <span v-if="log.tid" class="tid">[TID: {{ log.tid }}]</span>
        <span v-if="log.file_name" class="location">[{{ log.file_name }}<span v-if="log.function_name" class="function">:{{ log.function_name }}</span>:{{ log.line }}]</span>
        <span class="message">{{ log.msg }}</span>
      </div>
    </div>

    <div class="toast-container">
      <transition name="fade">
        <div v-if="toast.show" class="toast" :class="toast.type">
          {{ toast.message }}
        </div>
      </transition>
    </div>
  </div>
</template>

<style scoped>
@import url('https://fonts.googleapis.com/css2?family=JetBrains+Mono:wght@400;500;700&display=swap');

.viewer {
  display: flex;
  flex-direction: column;
  height: 100%;
  width: 100%;
  background: #1e1e1e;
  color: #d4d4d4;
  font-family: 'JetBrains Mono', 'Consolas', monospace;
}

.header {
  height: 60px;
  padding: 0 1.5rem;
  background-color: #252526;
  border-bottom: 1px solid #333;
  display: flex;
  align-items: center;
  justify-content: space-between;
  box-shadow: 0 4px 6px rgba(0,0,0,0.3);
  z-index: 10;
}

.status-indicator {
  display: flex;
  align-items: center;
  gap: 10px;
}

.status-marker {
  width: 8px;
  height: 8px;
  border-radius: 50%;
  background-color: #555;
  box-shadow: 0 0 8px rgba(0,0,0,0.3);
  transition: all 0.3s ease;
}

.status-marker.online {
  background-color: #4caf50;
  box-shadow: 0 0 10px rgba(76, 175, 80, 0.6);
}

.status-label {
  font-weight: 700;
  font-size: 0.9rem;
  letter-spacing: 0.5px;
  color: #e0e0e0;
}

.controls {
  display: flex;
  gap: 15px;
  align-items: center;
}

.level-selector {
  display: flex;
  align-items: center;
  gap: 8px;
}

.control-label {
  font-size: 0.8rem;
  color: #aaa;
  font-weight: 500;
}

.level-selector-wrapper {
  position: relative;
  display: flex;
  align-items: center;
}

.level-select {
  appearance: none;
  background: #2d2d2d;
  border: 1px solid #444;
  color: #eee;
  padding: 8px 36px 8px 12px;
  border-radius: 6px;
  font-family: inherit;
  font-size: 0.85rem;
  cursor: pointer;
  transition: all 0.2s cubic-bezier(0.4, 0, 0.2, 1);
  min-width: 100px;
}

.level-select:hover {
  background: #363636;
  border-color: #666;
}

.level-select:focus {
  outline: none;
  border-color: #4caf50;
  box-shadow: 0 0 0 2px rgba(76, 175, 80, 0.2);
}

.select-arrow {
  position: absolute;
  right: 10px;
  top: 50%;
  transform: translateY(-50%);
  pointer-events: none;
  color: #888;
  display: flex;
  align-items: center;
}

.search-box {
  position: relative;
  display: flex;
  align-items: center;
}

.search-icon {
  position: absolute;
  left: 10px;
  color: #888;
  display: flex;
  align-items: center;
}

.filter-input {
  background: #2d2d2d;
  border: 1px solid #444;
  color: #fff;
  padding: 8px 12px 8px 34px;
  border-radius: 6px;
  font-family: inherit;
  font-size: 0.85rem;
  width: 200px;
  transition: all 0.2s;
}

.filter-input:focus {
  outline: none;
  border-color: #4caf50;
  background: #363636;
}

.actions {
  display: flex;
  gap: 8px;
  align-items: center;
}

.action-btn {
  display: flex;
  align-items: center;
  justify-content: center;
  background: transparent;
  border: 1px solid transparent; 
  color: #ccc;
  width: 36px;
  height: 36px;
  border-radius: 6px;
  cursor: pointer;
  transition: all 0.2s;
}

.action-btn:hover {
  background: rgba(255, 255, 255, 0.1);
  color: #fff;
}

.action-btn.active {
  background: rgba(76, 175, 80, 0.2);
  color: #4caf50;
  border-color: rgba(76, 175, 80, 0.3);
}

.font-controls {
  display: flex;
  flex-direction: row; 
  gap: 4px;
  margin-right: 8px;
}

.action-btn.mini {
  width: auto;
  padding: 0 8px;
  font-size: 12px;
  font-weight: 600;
  height: 30px;
  border: 1px solid #444;
  background: #2d2d2d;
}

.action-btn.mini:hover {
  border-color: #666;
  background: #363636;
}

.indicator.connected {
  background-color: #4caf50;
  box-shadow: 0 0 8px #4caf50;
}
.indicator.disconnected {
  background-color: #f44336;
  box-shadow: 0 0 8px #f44336;
}

.status-text {
  font-weight: 600;
  letter-spacing: 0.5px;
}

.log-container {
  flex: 1;
  overflow-y: auto;
  padding: 0.5rem 0;
  font-size: 0.85rem;
  background: #1e1e1e;
  scroll-behavior: smooth;
}

.empty-state {
  display: flex;
  align-items: center;
  justify-content: center;
  height: 100%;
  color: #555;
  font-style: italic;
}

.log-entry {
  padding: 2px 1.5rem;
  display: flex;
  align-items: baseline;
  gap: 10px;
  border-left: 3px solid transparent;
  transition: background 0.1s;
  font-family: 'JetBrains Mono', monospace;
}

.log-entry:hover {
  background: #2a2d2e;
}

.timestamp { color: #858585; font-size: 0.8em; white-space: nowrap; }
.level { font-weight: 700; font-size: 0.8em; padding: 1px 4px; border-radius: 2px; min-width: 45px; text-align: center; white-space: nowrap; }
.tid { color: #569cd6; font-size: 0.8em; white-space: nowrap; }
.location { color: #6a9955; font-size: 0.8em; white-space: nowrap; }
.message { color: #cccccc; white-space: pre-wrap; word-break: break-all; flex: 1; }

/* Log Levels Styling - Matching aw_logger_settings.json */
.debug .level { color: #ffffff; background: rgba(255, 255, 255, 0.1); } /* white */
.debug { border-left-color: #ffffff; }

.info .level { color: #00ffff; background: rgba(0, 255, 255, 0.1); } /* cyan */
.info { border-left-color: #00ffff; }

.notice .level { color: #448aff; background: rgba(68, 138, 255, 0.1); } /* blue (adjusted for dark mode) */
.notice { border-left-color: #448aff; }

.warn .level { color: #ffff00; background: rgba(255, 255, 0, 0.1); } /* yellow */
.warn { border-left-color: #ffff00; }

.error .level { color: #ff0000; background: rgba(255, 0, 0, 0.1); } /* red */
.error { border-left-color: #ff0000; background: rgba(255, 0, 0, 0.05); }

.fatal .level { color: #ff00ff; background: rgba(255, 0, 255, 0.1); } /* magenta */
.fatal { border-left-color: #ff00ff; background: rgba(255, 0, 255, 0.05); }

.system {
  color: #808080;
  font-style: italic;
  padding: 5px 1.5rem;
  justify-content: center;
  border-bottom: 1px dashed #333;
}

/* Toast Styling */
.toast-container {
  position: fixed;
  top: 80px;
  left: 50%;
  transform: translateX(-50%);
  z-index: 100;
  pointer-events: none;
}

.toast {
  background: #333;
  color: #fff;
  padding: 10px 20px;
  border-radius: 4px;
  box-shadow: 0 4px 12px rgba(0,0,0,0.5);
  font-size: 0.9rem;
  border: 1px solid #444;
  display: flex;
  align-items: center;
  justify-content: center;
}

.toast.info { border-color: #4caf50; color: #4caf50; }

.fade-enter-active, .fade-leave-active {
  transition: opacity 0.3s, transform 0.3s;
}
.fade-enter-from, .fade-leave-to {
  opacity: 0;
  transform: translateY(-10px);
}

/* Scrollbar styling */
::-webkit-scrollbar {
  width: 10px;
}

::-webkit-scrollbar-track {
  background: #1e1e1e;
}

::-webkit-scrollbar-thumb {
  background: #424242;
  border-radius: 5px;
}

::-webkit-scrollbar-thumb:hover {
  background: #4f4f4f;
}
</style>
