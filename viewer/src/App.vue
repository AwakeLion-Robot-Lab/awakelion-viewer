<script setup>
import { computed, ref } from 'vue'

import LogViewer from './components/LogViewer.vue'
import TopicMonitor from './components/TopicMonitor.vue'
import logo from './assets/awakelion_logo.jpg'

const views = {
  logs: LogViewer,
  topics: TopicMonitor
}
const activeView = ref('logs')
const activeComponent = computed(() => views[activeView.value])
</script>

<template>
  <div class="app-shell">
    <header class="topbar">
      <div class="brand">
        <img :src="logo" alt="Awakelion logo" />
        <span>Awakelion Logger</span>
      </div>

      <nav class="tabs" role="tablist" aria-label="Viewer sections">
        <button
          v-for="(_, id) in views"
          :key="id"
          role="tab"
          :aria-selected="activeView === id"
          :class="{ active: activeView === id }"
          @click="activeView = id"
        >
          {{ id === 'logs' ? 'Logger' : 'Topic Monitor' }}
        </button>
      </nav>
    </header>

    <main class="content">
      <KeepAlive>
        <component :is="activeComponent" />
      </KeepAlive>
    </main>
  </div>
</template>

<style scoped>
.app-shell {
  display: grid;
  grid-template-rows: 50px minmax(0, 1fr);
  height: 100dvh;
  background: #1e1e1e;
}

.topbar {
  display: flex;
  align-items: center;
  gap: 24px;
  min-width: 0;
  padding: 0 12px;
  border-bottom: 1px solid #3a3a3a;
  background: #191919;
}

.brand {
  display: flex;
  align-items: center;
  gap: 10px;
  flex: none;
  color: #fff;
  font-size: 14px;
  font-weight: 700;
  white-space: nowrap;
}

.brand img {
  width: 42px;
  height: 32px;
  border-radius: 4px;
  background: #fff;
  object-fit: contain;
}

.tabs {
  display: flex;
  align-self: stretch;
  align-items: end;
  flex: 1;
  gap: 2px;
  min-width: 0;
  overflow-x: auto;
  scrollbar-width: none;
}

.tabs::-webkit-scrollbar {
  display: none;
}

.tabs button {
  height: 49px;
  padding: 0 14px;
  border: 0;
  border-bottom: 2px solid transparent;
  color: #999;
  background: transparent;
  cursor: pointer;
  flex: none;
}

.tabs button:hover {
  color: #ddd;
  background: #252525;
}

.tabs button.active {
  border-bottom-color: #65a96b;
  color: #fff;
}

.tabs button:focus-visible {
  outline: 2px solid #65a96b;
  outline-offset: -3px;
}

.content {
  min-height: 0;
  overflow: hidden;
}
</style>
