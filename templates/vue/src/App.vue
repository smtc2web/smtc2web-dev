<script setup lang="ts">
import { onUnmounted, ref } from "vue";
import {
  PLACEHOLDER,
  applyFontFamily,
  watchNow,
  type NowPlaying,
} from "./lib/smtc2web";

const now = ref<NowPlaying | null>(null);

// watchNow 会在数据变化时回调，播放中约 200ms 一次。
const stop = watchNow((data) => {
  now.value = data;
  if (data) applyFontFamily(data.font_family);
});

onUnmounted(stop);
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
