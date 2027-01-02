<script module lang="ts">
  // A read opens the library and returns the whole image. Limit concurrent
  // transfers and drop jobs that leave the viewport before they start.
  const pending = new Set<() => Promise<void>>();
  let active = 0;

  async function enqueue(read: () => Promise<void>) {
    pending.add(read);
    while (active < 4 && pending.size) {
      const job = pending.values().next().value!;
      pending.delete(job);
      active++;
      try {
        await job();
      } finally {
        active--;
      }
    }
  }
</script>

<script lang="ts">
  import { tr } from "./i18n.svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { ImageOff, BookOpen } from "@lucide/svelte";
  import type { Game } from "./catalog";

  let {
    game,
    kind = "cover",
    blur,
    small = false,
  }: { game: Game; kind?: "cover" | "banner"; blur: boolean; small?: boolean } = $props();
  let src = $state("");
  let failed = $state(false);

  function observe(node: HTMLElement) {
    const id = game.id;
    const type = kind;
    const stored = game[type];
    src = "";
    failed = false;
    if (!stored) return;
    let disposed = false;
    let current: (() => Promise<void>) | undefined;
    const release = () => {
      if (current) pending.delete(current);
      current = undefined;
      if (src) URL.revokeObjectURL(src);
      src = "";
      failed = false;
    };
    const observer = new IntersectionObserver(
      (entries) => {
        if (disposed) return;
        if (!entries[entries.length - 1].isIntersecting) {
          release();
          return;
        }
        if (current) return;
        const read = async () => {
          try {
            const bytes = await invoke<ArrayBuffer>("read_art", { game: id, kind: type });
            if (read !== current) return;
            const first = new Uint8Array(bytes)[0];
            const mime = first === 0x89 ? "image/png" : first === 0xff ? "image/jpeg" : "image/webp";
            src = URL.createObjectURL(new Blob([bytes], { type: mime }));
          } catch {
            if (read === current) failed = true;
          }
        };
        current = read;
        void enqueue(read);
      },
      { rootMargin: "240px" },
    );
    observer.observe(node);
    return () => {
      disposed = true;
      observer.disconnect();
      release();
    };
  }

  function unavailable(event: Event) {
    if (src && event.currentTarget instanceof HTMLImageElement && event.currentTarget.src === src) {
      URL.revokeObjectURL(src);
      src = "";
      failed = true;
    }
  }
</script>

<div class={["art", kind, { small }]} {@attach observe}>
  {#if failed}
    <ImageOff aria-label={tr("Изображение недоступно")} />
  {:else if src}
    <img
      alt={kind === "cover" ? tr("Обложка") : tr("Баннер")}
      {src}
      decoding="async"
      onerror={unavailable}
      class={{ blurred: kind === "cover" && blur && game.metadata.sensitive && !game.custom_cover }}
    />
  {:else if !small}
    <div class="fallback" aria-hidden="true">
      <svg viewBox="0 0 180 256" preserveAspectRatio="xMidYMax slice">
        <circle cx="126" cy="68" r="32" fill="var(--secondary)" opacity=".30" />
        <path d="M0 113L44 142L99 97L180 159V256H0Z" fill="var(--accent)" opacity=".18" />
        <path d="M0 173L40 153L77 173L130 125L180 137V256H0Z" fill="var(--secondary)" opacity=".26" />
        <path d="M0 150L42 173L89 181L180 153V256H0Z" fill="var(--panel)" opacity=".56" />
        <path d="M0 195Q60 170 100 199T180 190V256H0Z" fill="var(--accent)" opacity=".17" />
      </svg>
      <strong>{game.title}</strong>
    </div>
  {:else}
    <BookOpen aria-hidden="true" />
  {/if}
</div>

<style>
  .art {
    position: relative;
    display: grid;
    place-items: center;
    overflow: hidden;
    border-radius: 10px;
    background: var(--soft);
    color: var(--sub);
    isolation: isolate;
  }
  .cover {
    width: 100%;
    aspect-ratio: 1/1.42;
  }
  .banner {
    width: 100%;
    height: clamp(115px, 20vh, 230px);
    margin-bottom: 20px;
  }
  .small {
    width: 41px;
    border-radius: 5px;
    flex-shrink: 0;
  }
  .fallback,
  .fallback svg,
  img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .fallback {
    display: grid;
    align-items: end;
    padding: 11%;
    color: var(--text);
    background: linear-gradient(150deg, var(--panel), var(--soft));
  }
  .fallback strong {
    position: relative;
    display: -webkit-box;
    -webkit-line-clamp: 4;
    line-clamp:4;
    -webkit-box-orient: vertical;
    overflow: hidden;
    overflow-wrap: anywhere;
    line-height: 1.2;
    font-size: clamp(16px, 1.35vw, 22px);
  }
  .blurred {
    filter: blur(20px);
    transform: scale(1.3);
  }
</style>
