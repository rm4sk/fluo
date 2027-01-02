<script lang="ts" module>
  // Thumbnails decode full-size source files in Rust. Keep only two in flight.
  const queue: Array<() => Promise<void>> = [];
  let active = 0;
  function pump() {
    while (active < 2 && queue.length) {
      const task = queue.shift()!;
      active++;
      void task().finally(() => {
        active--;
        pump();
      });
    }
  }
</script>

<script lang="ts">
  import { tr } from "./i18n.svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { ImageOff } from "@lucide/svelte";
  let {
    game,
    shot,
    thumbnail = false,
    zoom = false,
    ready = $bindable(false),
  }: { game: number; shot: number; thumbnail?: boolean; zoom?: boolean; ready?: boolean } = $props();
  let src = $state("");
  let failed = $state(false);

  function observe(node: HTMLElement) {
    const args = { game, shot, thumbnail };
    let epoch = 0;
    let url = "";
    const clear = () => {
      epoch++;
      if (url) URL.revokeObjectURL(url);
      url = "";
      src = "";
      failed = false;
      ready = false;
    };
    const observer = new IntersectionObserver(
      ([entry]) => {
        clear();
        if (!entry.isIntersecting) return;
        const ticket = epoch;
        const load = async () => {
          if (ticket !== epoch) return;
          try {
            const bytes = await invoke<ArrayBuffer>("screenshot_image", args);
            if (ticket !== epoch) return;
            const header = new Uint8Array(bytes)[0];
            const type = header === 0x89 ? "image/png" : header === 0xff ? "image/jpeg" : "image/webp";
            url = URL.createObjectURL(new Blob([bytes], { type }));
            src = url;
          } catch {
            if (ticket === epoch) failed = true;
          }
        };
        if (args.thumbnail) queue.push(load);
        else queue.unshift(load);
        pump();
      },
      { rootMargin: "160px" },
    );
    observer.observe(node);
    return () => {
      observer.disconnect();
      clear();
    };
  }
</script>

<div class={{ photo: true, thumbnail, zoom }} {@attach observe}>
  {#if failed}
    <div class="missing"><ImageOff />{tr("Файл недоступен")}</div>
  {:else if src}
    <img
      alt={thumbnail ? "" : tr("Скриншот игры")}
      {src}
      decoding="async"
      onload={() => (ready = true)}
      onerror={() => {
        failed = true;
        ready = false;
      }}
    />
  {/if}
</div>

<style>
  .photo {
    width: 100%;
    height: 100%;
    display: grid;
    place-items: center;
    overflow: auto;
    min-width: 0;
    min-height: 0;
  }
  .photo img {
    display: block;
    max-width: 100%;
    max-height: 100%;
    object-fit: contain;
    min-width: 0;
    min-height: 0;
  }
  .photo:not(.zoom) {
    grid-template-columns: minmax(0, 1fr);
    grid-template-rows: minmax(0, 1fr);
  }
  .thumbnail {
    aspect-ratio: 16/9;
    height: auto;
    overflow: hidden;
    background: var(--soft);
    border-radius: 8px;
  }
  .thumbnail img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .zoom {
    display: flex;
  }
  .zoom img {
    flex: none;
    max-width: none;
    max-height: none;
    margin: auto;
  }
  .missing {
    display: grid;
    justify-items: center;
    gap: 6px;
    color: var(--sub);
    font-size: 12px;
  }
</style>
