<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import {
    PLACEHOLDER,
    applyFontFamily,
    watchNow,
    type NowPlaying,
  } from "./lib/smtc2web";

  let now: NowPlaying | null = null;
  let stop: (() => void) | undefined;

  // 若发现项目里已有 data-testid="app"，说明入口不同，请改用新文件自行接线。
  onMount(() => {
    stop = watchNow((data) => {
      now = data;
      if (data) applyFontFamily(data.font_family);
    });
  });

  onDestroy(() => stop?.());
</script>

<main class="card">
  <div class="cover">
    {#if now?.album_art}
      <img src={now.album_art} alt="专辑封面" />
    {:else}
      <div class="cover-fallback">♪</div>
    {/if}
  </div>

  <section class="info">
    <h1 class="title">{now?.title || "等待播放"}</h1>
    <p class="artist">{now?.artist || PLACEHOLDER}</p>
    <p class="album">{now?.album || PLACEHOLDER}</p>

    <div class="progress">
      <span class="time">{now?.position || "0:00"}</span>
      <div class="track">
        <div class="bar" style="width: {now?.pct ?? 0}%"></div>
      </div>
      <span class="time">{now?.duration || "0:00"}</span>
    </div>
  </section>
</main>
