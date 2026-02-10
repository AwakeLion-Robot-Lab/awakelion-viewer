<script setup>
</script>

<template>
  <div class="placeholder">
    <div class="placeholder__card">
      <p class="eyebrow">Topics</p>
      <h2>Topic views coming soon</h2>
      <p class="muted">This space will host topic-based filters and dashboards. Stay tuned.</p>
    </div>
  </div>
</template>

<style scoped>
.placeholder {
  height: 100%;
  display: grid;
  place-items: center;
  background: linear-gradient(180deg, #1e1e1e 0%, #161616 100%);
  color: #d4d4d4;
  font-family: 'JetBrains Mono', 'Consolas', monospace;
}

.placeholder__card {
  padding: 32px 36px;
  border-radius: 16px;
  background: #0f0f0f;
  border: 1px solid #222;
  box-shadow: 0 10px 40px rgba(0, 0, 0, 0.35);
  max-width: 520px;
}

.eyebrow {
  margin: 0 0 8px;
  text-transform: uppercase;
  letter-spacing: 2px;
  font-size: 12px;
  color: #7ddc8c;
}

h2 {
  margin: 0 0 10px;
  font-size: 24px;
}

.muted {
  margin: 0;
  color: #9e9e9e;
  font-size: 14px;
  line-height: 1.6;
}
</style>