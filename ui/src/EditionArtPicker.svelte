<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { ArrowLeft, Download, Image } from "@lucide/svelte";
  import { onDestroy, untrack } from "svelte";
  import { tr } from "./i18n.svelte";
  import { artRequest, filterEditionArt, type ArtKind, type EditionImage } from "./art";
  import type { Game } from "./catalog";

  let { game, kind, busy = $bindable(false), back, saved }: {
    game: Game;
    kind: ArtKind;
    busy?: boolean;
    back: () => void;
    saved: () => Promise<void>;
  } = $props();

  const request = untrack(() => ({ ...artRequest(game, kind), vn: game.vndb_id }));
  let images = $state.raw<EditionImage[] | null>(null);
  let search = $state("");
  let rows = $derived(filterEditionArt(images ?? [], search));
  let ticket = "";
  let preview = "";
  let src = $state("");
  let index = $state(-1);
  let ready = $state(false);
  let loading = $state(false);
  let error = $state("");

  function discard(token: string) {
    if (token) void invoke("discard_art_preview", { token }).catch(() => {});
  }

  function clearPreview() {
    discard(preview);
    preview = "";
    if (src) URL.revokeObjectURL(src);
    src = error = "";
    index = -1;
    ready = loading = false;
  }

  function clear() {
    clearPreview();
    discard(ticket);
    ticket = "";
    images = null;
    search = "";
  }
  onDestroy(clear);

  async function load() {
    if (busy || loading || !request.vn) return;
    clear();
    const token = crypto.randomUUID();
    ticket = token;
    loading = true;
    try {
      const result = await invoke<EditionImage[]>("list_edition_art", { ...request, token });
      if (token === ticket) images = result;
      else discard(token);
    } catch (reason) {
      if (token === ticket) error = tr(String(reason));
    } finally {
      if (token === ticket) loading = false;
    }
  }

  async function show(next: number) {
    if (loading || busy || !ticket || !images?.[next]) return;
    clearPreview();
    const token = crypto.randomUUID();
    preview = token;
    index = next;
    loading = true;
    try {
      const bytes = await invoke<ArrayBuffer>("preview_edition_art", { ticket, index, token });
      if (preview === token) src = URL.createObjectURL(new Blob([bytes], { type: "image/png" }));
      else discard(token);
    } catch (reason) {
      if (token === preview) error = tr(String(reason));
    } finally {
      if (token === preview) loading = false;
    }
  }

  async function save() {
    if (busy || !preview || !ready || loading) return;
    busy = true;
    try {
      await invoke("save_art_preview", { token: preview });
      preview = "";
      await saved();
    } catch (reason) {
      clear();
      error = tr(String(reason));
    } finally {
      busy = false;
    }
  }
</script>

<div class="bar">
  <button aria-label={tr("Назад")} disabled={busy} onclick={back}><ArrowLeft /></button>
  <strong>{kind === "cover" ? tr("Обложки изданий") : tr("Баннеры изданий")}</strong>
  {#if images?.length}<span>{rows.length} / {images.length}</span>{/if}
</div>
{#if images?.length}
  <div class="columns">
    <div class="options">
      <input type="search" aria-label={tr("Поиск по изданиям")} placeholder={tr("Название, язык или размер")}
        disabled={loading || busy} bind:value={search} oninput={clearPreview} />
      <div class="results" role="group" aria-label={tr("Издания VNDB")}>
        {#each rows as { image, index: original } (original)}
          <button class={{ active: original === index }} aria-pressed={original === index}
            disabled={busy || loading} onclick={() => show(original)}>
            <strong title={image.title}>{image.title}</strong>
            <small>{[image.id, image.languages.join(", "), image.width + "×" + image.height].filter(Boolean).join(" · ")}</small>
          </button>
        {:else}
          <small>{tr("Ничего не найдено")}</small>
        {/each}
      </div>
    </div>
    <div class="sample" aria-busy={loading}>
      {#if loading}
        <small role="status">{tr("Загрузка изображения…")}</small>
      {:else if error}
        <small role="alert">{error}</small>
      {:else if src}
        <img {src} alt={kind === "cover" ? tr("Обложка") : tr("Баннер")}
          onload={() => (ready = true)} onerror={() => { error = tr("Изображение недоступно"); ready = false; }} />
      {:else}
        <small>{tr("Выберите издание, чтобы скачать и посмотреть изображение.")}</small>
      {/if}
    </div>
  </div>
  <div class="actions">
    {#if loading}
      <button onclick={clearPreview}>{tr("Отменить загрузку")}</button>
    {:else}
      <button class="primary" disabled={!ready || busy} onclick={save}><Image />
        {kind === "cover" ? tr("Сделать обложкой") : tr("Сделать баннером")}
      </button>
    {/if}
  </div>
{:else}
  <div class="intro">
    {#if loading}
      <p role="status">{tr("Загрузка…")}</p>
      <button onclick={clear}>{tr("Отменить загрузку")}</button>
    {:else if images}
      <p>{tr("Для этой игры нет подходящих изображений изданий.")}</p>
    {:else}
      <p>{tr("Fluo отправит в VNDB номер новеллы и получит список изображений. Вы сами выбираете, какие из них скачать для просмотра.")}</p>
      {#if error}<small role="alert">{error}</small>{/if}
      <button class="primary" onclick={load}><Download />{tr("Получить список из VNDB")}</button>
    {/if}
  </div>
{/if}

<style>
  .bar, .actions { display: flex; align-items: center; gap: 8px; }
  .bar { margin: 12px 0; }
  .actions { margin-top: 12px; justify-content: flex-end; }
  .columns {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
    gap: 12px;
    height: clamp(185px, 44dvh, 332px);
    grid-template-rows: minmax(0, 1fr);
  }
  .options, .results button { display: grid; gap: 6px; min-width: 0; }
  .options { grid-template-rows: auto minmax(0, 1fr); grid-template-columns: minmax(0, 1fr); }
  .options input { width: 100%; min-width: 0; }
  .results { overflow: auto; }
  .results button { width: 100%; text-align: left; gap: 2px; grid-template-columns: minmax(0, 1fr); }
  .results strong { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .sample, .intro { background: var(--input); border-radius: 12px; border: 1px solid var(--line); display: grid; place-items: center; text-align: center; }
  .intro { padding: 26px; gap: 14px; }
  .intro p { max-width: 400px; margin: 0; }
  .sample { grid-template: minmax(0,1fr) / minmax(0,1fr); overflow: hidden; }
  .sample small { padding: 12px; }
  .sample img { width: 100%; height: 100%; object-fit: contain; }
  [role="alert"] { color: var(--text); }
</style>
