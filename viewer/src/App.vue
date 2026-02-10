<script setup>
import { ref, computed } from 'vue'
import LogViewer from './components/LogViewer.vue'
import TopicMonitor from './components/TopicMonitor.vue'
import logo from '@/assets/awakelion_logo.jpg'

const IconFileText = `
  <path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z"></path>
  <polyline points="14 2 14 8 20 8"></polyline>
  <line x1="16" y1="13" x2="8" y2="13"></line>
  <line x1="16" y1="17" x2="8" y2="17"></line>
  <polyline points="10 9 9 9 8 9"></polyline>
`

const IconActivity = `
  <polyline points="22 12 18 12 15 21 9 3 6 12 2 12"></polyline>
`

// Toggle Icons
const IconChevronLeft = `
  <polyline points="15 18 9 12 15 6"></polyline>
`
const IconChevronRight = `
  <polyline points="9 18 15 12 9 6"></polyline>
`

const tabs = [
  { id: 'live', label: 'Logger', component: LogViewer, iconPath: IconFileText },
  { id: 'topics', label: 'Topic Monitor', component: TopicMonitor, iconPath: IconActivity }
]

const activeTab = ref('live')
const activeComponent = computed(() => {
  return tabs.find(tab => tab.id === activeTab.value)?.component || LogViewer
})

const setTab = (id) => {
  activeTab.value = id
}

const sidebarCollapsed = ref(false)
const toggleSidebar = () => {
  sidebarCollapsed.value = !sidebarCollapsed.value
}
</script>

<template>
  <div class="app-shell" :style="{ '--sidebar-width': sidebarCollapsed ? '64px' : '240px' }">
    <aside class="sidebar" :class="{ collapsed: sidebarCollapsed }">
      <div class="sidebar__brand" :title="sidebarCollapsed ? 'Awakelion Viewer' : ''">
        <img :src="logo" class="brand-logo" alt="Awakelion" />
        <transition name="fade">
          <div class="brand-text" v-if="!sidebarCollapsed">
            <div class="brand-title">Awakelion Viewer</div>
            <div class="brand-sub">System Monitor</div>
          </div>
        </transition>
      </div>

      <nav class="sidebar__nav">
        <button
          v-for="tab in tabs"
          :key="tab.id"
          class="nav-item"
          :class="{ active: tab.id === activeTab }"
          @click="setTab(tab.id)"
        >
          <svg 
            xmlns="http://www.w3.org/2000/svg" 
            width="24" height="24" viewBox="0 0 24 24" 
            fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"
            class="nav-icon"
            v-html="tab.iconPath"
          >
          </svg>
          <transition name="fade">
            <span class="nav-label" v-if="!sidebarCollapsed">{{ tab.label }}</span>
          </transition>
          
          <!-- Tooltip on hover when collapsed -->
          <div class="nav-tooltip" v-if="sidebarCollapsed">
            {{ tab.label }}
          </div>
        </button>
      </nav>

      <button class="collapse-btn" @click="toggleSidebar" :title="sidebarCollapsed ? 'Expand Side Bar' : 'Collapse Side Bar'">
        <svg 
          xmlns="http://www.w3.org/2000/svg" 
          width="20" height="20" viewBox="0 0 24 24" 
          fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"
          class="nav-icon"
          v-html="sidebarCollapsed ? IconChevronRight : IconChevronLeft"
        >
        </svg>
      </button>
    </aside>

    <main class="content">
      <component :is="activeComponent" />
    </main>
  </div>
</template>

<style scoped>
.app-shell {
  display: grid;
  grid-template-columns: var(--sidebar-width, 240px) 1fr;
  grid-template-rows: 100vh;
  background: #111;
  color: #d4d4d4;
  font-family: 'JetBrains Mono', 'Consolas', monospace;
  transition: grid-template-columns 0.3s cubic-bezier(0.25, 0.8, 0.25, 1);
}

.sidebar {
  display: flex;
  flex-direction: column;
  gap: 16px;
  padding: 16px;
  background: #0d0d0d;
  border-right: 1px solid #222;
  overflow: visible;
  z-index: 100;
  transition: padding 0.3s ease;
}

.sidebar.collapsed {
  padding: 16px 10px;
  align-items: center;
}

.sidebar__brand {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 4px 0;
  height: 48px;
  white-space: nowrap;
  margin-bottom: 8px;
}

.brand-logo {
  width: 32px;
  height: 32px;
  border-radius: 6px;
  object-fit: cover;
  flex-shrink: 0;
}

.brand-text {
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.brand-title {
  font-weight: 700;
  letter-spacing: 0.5px;
  color: #fff;
}

.brand-sub {
  font-size: 12px;
  color: #7ddc8c;
  opacity: 0.9;
}

.sidebar__nav {
  display: flex;
  flex-direction: column;
  gap: 8px;
  width: 100%;
  flex: 1;
}

.nav-item {
  position: relative;
  display: flex;
  align-items: center;
  gap: 12px;
  text-align: left;
  background: transparent;
  border: none;
  color: #888;
  padding: 12px;
  border-radius: 8px;
  cursor: pointer;
  transition: all 0.2s ease;
  font-size: 14px;
  height: 48px;
}

.nav-item:hover {
  background: rgba(255, 255, 255, 0.05);
  color: #fff;
}

.nav-item.active {
  background: #2f9e44;
  color: #fff;
  box-shadow: 0 4px 12px rgba(47, 158, 68, 0.3);
}

.nav-icon {
  width: 20px;
  height: 20px;
  flex-shrink: 0;
}

.nav-label {
  white-space: nowrap;
  font-weight: 500;
}

.nav-tooltip {
  position: absolute;
  left: 100%;
  top: 50%;
  transform: translateY(-50%) translateX(10px);
  background: #333;
  color: #fff;
  padding: 6px 12px;
  border-radius: 4px;
  font-size: 12px;
  white-space: nowrap;
  pointer-events: none;
  opacity: 0;
  visibility: hidden;
  transition: opacity 0.2s, transform 0.2s;
  box-shadow: 0 2px 8px rgba(0,0,0,0.5);
  z-index: 1000;
}

.nav-tooltip::before {
  content: '';
  position: absolute;
  left: -4px;
  top: 50%;
  transform: translateY(-50%);
  border-top: 4px solid transparent;
  border-bottom: 4px solid transparent;
  border-right: 4px solid #333;
}

.nav-item:hover .nav-tooltip {
  opacity: 1;
  visibility: visible;
  transform: translateY(-50%) translateX(15px);
}

.collapse-btn {
  background: transparent;
  border: none;
  color: #666;
  height: 40px;
  width: 100%;
  border-radius: 8px;
  cursor: pointer;
  display: flex;
  align-items: center;
  justify-content: flex-end;
  padding: 0 12px;
  transition: all 0.2s ease;
  margin-top: auto;
}

.sidebar.collapsed .collapse-btn {
  justify-content: center;
  padding: 0;
}

.collapse-btn:hover {
  background: rgba(255, 255, 255, 0.05);
  color: #fff;
}

.content {
  min-height: 100vh;
  background: #1e1e1e;
  overflow: hidden;
}

/* Transitions */
.fade-enter-active,
.fade-leave-active {
  transition: opacity 0.2s ease;
}

.fade-enter-from,
.fade-leave-to {
  opacity: 0;
  position: absolute;
}

.sidebar.collapsed .nav-item {
  justify-content: center;
  padding: 12px 0;
}

@media (max-width: 640px) {
  .app-shell {
    grid-template-columns: 1fr !important;
    grid-template-rows: auto 1fr;
  }
  
  .sidebar {
    flex-direction: row;
    justify-content: space-between;
    height: 60px;
    padding: 0 16px;
    border-right: none;
    border-bottom: 1px solid #222;
  }
  
  .collapse-btn,
  .brand-sub {
    display: none;
  }
  
  .sidebar__nav {
    flex-direction: row;
    width: auto;
    flex: 0;
  }
  
  .nav-tooltip {
    display: none !important;
  }
}
</style>
