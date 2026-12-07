<script setup lang="ts">
import {
  PLACEHOLDER,
  applyFontFamily,
  watchNow,
  type NowPlaying,
} from "~/lib/smtc2web";

const now = ref<NowPlaying | null>(null);
let stop: (() => void) | undefined;

// s.mtc2web 页面需要在浏览器端轮询，onMounted 保证只在客户端执行。
onMounted(() => {
  stop = watchNow((data) => {
    now.value = data;
    if (data) applyFontFamily(data.font_family);
  });
});

onUnmounted(() => stop?.());
</script>

<template>
  <main class="card">
    <div class="cover">
      <img v-if="now?.album_art" :src="now.album_art" alt="专辑封面" />
      <div v-else class="cover-fallback">♪</div>
    </div>

    <section class="info">
      <h1 class="title">{{ now?.title || "等待播放" }}</h1>
      <p class="artist">{{ now?.artist || PLACEHOLDER }}</p>
      <p class="album">{{ now?.album || PLACEHOLDER }}</p>

      <div class="progress">
        <span class="time">{{ now?.position || "0:00" }}</span>
        <div class="track">
          <div class="bar" :style="{ width: `${now?.pct ?? 0}%` }" />
        </div>
        <span class="time">{{ now?.duration || "0:00" }}</span>
      </div>
    </section>
  </main>
</template>

<style>
/* 全局样式：主题浮层需要覆盖整页，不能限定在组件作用域内。 */
@import "~/style.css";
</style>
