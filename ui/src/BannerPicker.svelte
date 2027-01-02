<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { ArrowLeft, ChevronLeft, ChevronRight, Download, Image } from "@lucide/svelte";
  import { tr } from "./i18n.svelte";
  import { bannerRequest } from "./art";
  import type { Game } from "./catalog";
  import ShotImage from "./ShotImage.svelte";

  let { game, busy = $bindable(false), back, saved }: {
    game: Game;
    busy?: boolean;
    back: () => void;
    saved: () => Promise<void>;
  } = $props();

  // Changes to the library while this picker is open must invalidate the save.
  const request = untrack(() => bannerRequest(game));
  let shots = $state.raw<Array<{ id: number }>>([]);
  let keys = $state.raw<string[]>([]);
  let remote = $state(false);
  let index = $state(0);
  let ready = $state(false);
  let loading = $state(true);
  let error = $state("");
  let src = $state("");
  let token = $state("");
  let epoch = 0;
  let count = $derived(remote ? keys.length : shots.length);

  function discard(id: string) {
    void invoke("discard_art_preview", { token: id }).catch(() => {});
  }

  function clear() {
    epoch++;
    if (src) URL.revokeObjectURL(src);
    if (token) discard(token);
    src = token = error = "";
    ready = false;
    loading = false;
  }

  async function chooseSource(vn: boolean) {
    if (busy) return;
    clear();
    remote = vn;
    index = 0;
    keys = [];
    shots = [];
    loading = true;
    const generation = epoch;
    try {
      if (vn) {
        const list = await invoke<string[]>("vn_banner_keys", request);
        if (generation === epoch) keys = list;
      } else {
        const list = await invoke<Array<{ id: number }>>("screenshots", { game: request.game });
        if (generation === epoch) shots = list;
      }
    } catch (reason) {
      if (generation === epoch) error = tr(String(reason));
    } finally {
      if (generation === epoch) loading = false;
    }
  }

  async function show(next: number) {
    if (busy || loading || next < 0 || next >= count) return;
    clear();
    index = next;
    if (!remote) return;
    loading = true;
    const id = crypto.randomUUID();
    token = id;
    try {
      const png = await invoke<ArrayBuffer>("preview_vn_banner", { ...request, key: keys[index], token: id });
      if (token !== id) {
        discard(id);
        return;
      }
      src = URL.createObjectURL(new Blob([png], { type: "image/png" }));
    } catch (reason) {
      if (token === id) error = tr(String(reason));
    } finally {
      if (token === id) loading = false;
    }
  }

  async function save() {
    if (busy || loading || !ready) return;
    busy = true;
    try {
      if (remote) {
        await invoke("save_art_preview", { token });
        token = "";
      } else {
        const { game, expected } = request;
        await invoke("screenshot_banner", { game, expected, shot: shots[index].id });
      }
      await saved();
    } catch (reason) {
      clear();
      error = tr(String(reason));
    } finally {
      busy = false;
    }
  }

  onMount(() => {
    void chooseSource(false);
    return clear;
  });
</script>

<div class="sources" role="group" aria-label={tr("Выбрать кадр")}>
  <button aria-label={tr("Назад")} disabled={busy} onclick={back}><ArrowLeft /></button>
  <button class={{ active: !remote }} aria-pressed={!remote} disabled={busy} onclick={() => chooseSource(false)}>
    {tr("Скриншоты игры")}
  </button>
  {#if request.vn}
    <button class={{ active: remote }} aria-pressed={remote} disabled={busy} onclick={() => chooseSource(true)}>
      {tr("Кадры VNDB")}
    </button>
  {/if}
</div>

<div class="frame" aria-busy={loading}>
  {#if loading}
    <span role="status">{tr("Загрузка…")}</span>
  {:else if error}
    <div role="alert">{error}</div>
  {:else if !count}
    <span>{remote ? tr("В данных VNDB нет подходящего изображения.") : tr("У этой игры пока нет скриншотов.")}</span>
  {:else if !remote}
    {#key shots[index].id}
      <ShotImage game={request.game} shot={shots[index].id} bind:ready />
    {/key}
  {:else if src}
    <img {src} alt={tr("Кадр VNDB")} onload={() => (ready = true)}
      onerror={() => { ready = false; error = tr("Изображение недоступно"); }} />
  {:else}
    <div class="consent">
      <p>{tr("При просмотре Fluo скачивает с VNDB по одному кадру. Баннер изменится после подтверждения.")}</p>
      <button onclick={() => show(0)}><Download />{tr("Показать первый кадр")}</button>
    </div>
  {/if}
</div>

<div class="controls">
  {#if count}
    <button aria-label={tr("Предыдущий кадр")} disabled={busy || loading || index === 0} onclick={() => show(index - 1)}>
      <ChevronLeft />
    </button>
    <span aria-live="polite">{index + 1} / {count}</span>
    <button aria-label={tr("Следующий кадр")} disabled={busy || loading || index + 1 >= count || (remote && !token && !error)}
      onclick={() => show(index + 1)}><ChevronRight /></button>
  {/if}
  {#if loading && remote}
    <button class="end" onclick={() => chooseSource(true)}>{tr("Отменить загрузку")}</button>
  {:else if error}
    <button class="end" disabled={busy} onclick={() => count && remote ? show(index) : chooseSource(remote)}>
      {tr("Повторить")}
    </button>
  {:else}
    <button class="primary end" disabled={!ready || busy || loading} onclick={save}>
      <Image />{tr("Сделать баннером")}
    </button>
  {/if}
</div>

<style>
  .sources, .controls { display: flex; align-items: center; flex-wrap: wrap; gap: 6px; }
  .sources { margin: 16px 0 12px; }
  .frame {
    background: var(--input);
    color: var(--sub);
    border: 1px solid var(--line);
    border-radius: 12px;
    display: grid;
    grid-template: minmax(0, 1fr) / minmax(0, 1fr);
    place-items: center;
    overflow: hidden;
    height: clamp(150px, 42dvh, 300px);
    text-align: center;
  }
  .frame img { width: 100%; height: 100%; object-fit: contain; }
  .consent { display: grid; justify-items: center; gap: 14px; max-width: 380px; }
  .consent, .frame span, [role="alert"] { padding: 14px; }
  .consent p { margin: 0; font-size: 14px; }
  .controls { margin-top: 12px; font-variant-numeric: tabular-nums; }
  .frame span, .controls span { margin: 0; }
  .controls span { font-size: 13px; min-width: 46px; justify-content: center; }
  .end { margin-left: auto; }
</style>
