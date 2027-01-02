<script lang="ts">
  import { tr, locale } from "./i18n.svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { onMount } from "svelte";
  import {
    ArrowDown,
    ArrowUp,
    ChevronLeft,
    ChevronRight,
    Copy,
    FolderOpen,
    Image,
    ImagePlus,
    Trash2,
    X,
    ZoomIn,
    ZoomOut,
  } from "@lucide/svelte";
  import ShotImage from "./ShotImage.svelte";
  import { clampMenu, copyShortcut, copyShot } from "./shot-actions";
  type Shot = {
    id: number;
    created: string;
    added: string;
    width: number;
    height: number;
    size: number;
    source: string | null;
    note: string | null;
  };
  type Report = { added: number; skipped: number; issue: string | null };
  let { game, refresh }: { game: number; refresh: () => Promise<void> } = $props();
  let shots = $state.raw<Shot[]>([]);
  let oldest = $state(false);
  let rows = $derived(oldest ? [...shots].reverse() : shots);
  let limit = $state(8);
  let index = $state(-1);
  let current = $derived(rows[index]);
  let zoom = $state(false);
  let ready = $state(false);
  let confirming = $state(false);
  let busy = $state(false);
  let issue = $state("");
  let notice = $state("");
  let dialog: HTMLDialogElement;
  let menu = $state<{ shot: number; x: number; y: number } | null>(null);
  let popup: HTMLDialogElement;
  const date = (time: string) =>
    new Date(time).toLocaleString(locale.language, { dateStyle: "medium", timeStyle: "short" });

  async function load() {
    shots = await invoke<Shot[]>("screenshots", { game });
  }
  export function reloadShots() {
    void run(async () => {
      const selected = current?.id;
      await load();
      if (selected !== undefined) index = rows.findIndex((shot) => shot.id === selected);
    });
  }
  async function run(action: () => Promise<void>) {
    if (busy) return;
    busy = true;
    issue = "";
    notice = "";
    try {
      await action();
    } catch (error) {
      issue = tr(error instanceof Error ? error.message : String(error));
    } finally {
      busy = false;
    }
  }
  onMount(() => {
    void run(load);
  });
  function add() {
    void run(async () => {
      const result = await invoke<Report | null>("import_screenshots", { game });
      if (!result) return;
      await load();
      oldest = false;
      notice = tr("Добавлено снимков —") + " " + result.added;
      if (result.skipped) issue = tr("Пропущено —") + " " + result.skipped + ". " + tr(result.issue ?? "");
    });
  }
  function show(next: number, remove = false) {
    if (busy || !rows[next]) return;
    index = next;
    zoom = false;
    confirming = remove;
    notice = "";
    issue = "";
  }
  function mount(node: HTMLDialogElement) {
    dialog = node;
    node.showModal();
  }
  function keys(e: KeyboardEvent) {
    if (current && !busy && !confirming && ready && copyShortcut(e, !!window.getSelection()?.toString())) {
      e.preventDefault();
      copy(current.id);
      return;
    }
    if (!current || busy || e.altKey || e.ctrlKey || e.metaKey || confirming) return;
    if (e.key === "ArrowLeft" || e.key === "ArrowRight") {
      e.preventDefault();
      show(index + (e.key === "ArrowLeft" ? -1 : 1));
    }
  }
  function openMenu(e: MouseEvent, shot: number) {
    e.preventDefault();
    if (busy) return;
    const box = (e.currentTarget as HTMLElement).getBoundingClientRect();
    menu = { shot, x: e.clientX || box.left, y: e.clientY || box.bottom };
  }
  function placeMenu() {
    if (!menu || !popup?.open) return;
    const { x, y } = clampMenu(menu, popup.getBoundingClientRect(), innerWidth, innerHeight);
    popup.style.left = x + "px";
    popup.style.top = y + "px";
  }
  function mountMenu(element: HTMLDialogElement) {
    popup = element;
    popup.showModal();
    placeMenu();
  }
  function choose(action: "open" | "copy" | "folder" | "banner" | "remove") {
    if (!menu) return;
    const { shot } = menu;
    popup.close();
    if (action === "copy") copy(shot);
    else if (action === "folder") reveal(shot);
    else if (action === "banner") banner(shot);
    else show(rows.findIndex((row) => row.id === shot), action === "remove");
  }
  function copy(shot: number) {
    void run(async () => {
      await copyShot(game, shot, invoke, navigator.clipboard, window.ClipboardItem, tr);
      notice = tr("Скриншот скопирован");
    });
  }
  function reveal(shot: number) {
    void run(async () => {
      await invoke("reveal_screenshot", { game, shot });
    });
  }
  function banner(shot: number) {
    void run(async () => {
      await invoke("screenshot_banner", { game, shot });
      await refresh();
      notice = tr("Баннер обновлён");
    });
  }
  function remove() {
    void run(async () => {
      const shot = current.id;
      await invoke("remove_screenshot", { game, shot });
      confirming = false;
      zoom = false;
      if (rows.length === 1) dialog.close();
      index = Math.min(index, rows.length - 2);
      shots = shots.filter((s) => s.id !== shot);
      notice = tr("Снимок убран из галереи");
    });
  }
</script>

<svelte:window onkeydown={keys} onresize={placeMenu} />
<div class="gallery">
  <div class="heading">
    <h2>{tr("Скриншоты")}{shots.length ? " (" + shots.length + ")" : ""}</h2>
    {#if shots.length > 1}
      <button
        onclick={() => {
          oldest = !oldest;
          limit = 8;
        }}
        disabled={busy}
      >
        {#if oldest}<ArrowUp />{tr("Сначала старые")}{:else}<ArrowDown />{tr("Сначала новые")}{/if}
      </button>
    {/if}
    <button onclick={() => run(() => invoke<void>("open_screenshot_folder", { game }))} disabled={busy}>
      <FolderOpen />{tr("Папка скриншотов")}
    </button>
    <button class="add" onclick={add} disabled={busy}><ImagePlus />{tr("Импорт")}</button>
  </div>
  {#if !current && issue}<div role="alert" class="alert">{issue}</div>{/if}
  {#if !current && notice}<p role="status">{notice}</p>{/if}
  {#if shots.length}
    <div class="strip">
      {#each rows.slice(0, limit) as shot, i (shot.id)}
        <button
          class="thumb"
          disabled={busy}
          aria-label={(tr("Открыть скриншот") + " ") + (i + 1)}
          aria-haspopup="dialog"
          oncontextmenu={(event) => openMenu(event, shot.id)}
          title={date(shot.created)}
          onclick={() => show(i)}
        >
          <ShotImage {game} shot={shot.id} thumbnail />
          <small>{date(shot.created)}</small>
        </button>
      {/each}
    </div>
    {#if limit < rows.length}
      <button onclick={() => (limit += 16)}>{tr("Показать ещё (")}{rows.length - limit})</button>
    {/if}
  {:else if !busy}
    <p>{tr("Добавьте скриншоты игры в формате PNG, JPEG или WebP.")}</p>
  {/if}
</div>
{#if menu}
  <dialog class="shot-menu" aria-label={tr("Действия со скриншотом")} closedby="any"
    {@attach mountMenu} onclose={() => (menu = null)}>
    <button onclick={() => choose("open")}><ZoomIn />{tr("Открыть")}</button>
    <button onclick={() => choose("folder")}><FolderOpen />{tr("Показать в папке")}</button>
    <button onclick={() => choose("copy")}><Copy />{tr("Скопировать изображение")}</button>
    <button onclick={() => choose("banner")}><Image />{tr("Сделать баннером")}</button>
    <button class="remove" onclick={() => choose("remove")}><Trash2 />{tr("Убрать из галереи")}</button>
  </dialog>
{/if}
{#if current}
  <dialog
    class="viewer"
    {@attach mount}
    aria-label={tr("Просмотр скриншотов")}
    onclose={() => {
      index = -1;
      confirming = false;
    }}
    closedby="any"
  >
    <div class="controls">
      <strong>{index + 1} {tr("из")} {rows.length}</strong>
      <span>{date(current.created)}</span>
      <button aria-label={tr("Закрыть просмотр")} onclick={() => dialog.close()}><X /></button>
    </div>
    <div class="stage">
      <button
        aria-label={tr("Предыдущий скриншот")}
        disabled={busy || confirming || !index}
        onclick={() => show(index - 1)}><ChevronLeft /></button
      >
      {#key current.id}<ShotImage {game} shot={current.id} {zoom} bind:ready />{/key}
      <button
        aria-label={tr("Следующий скриншот")}
        disabled={busy || confirming || index === rows.length - 1}
        onclick={() => show(index + 1)}><ChevronRight /></button
      >
    </div>
    <div>
      {#if current.note}<p class="note">{current.note}</p>{/if}
      {#if issue}<div class="alert" role="alert">{issue}</div>{/if}
      {#if notice}<p role="status">{notice}</p>{/if}
      <div class="controls">
        {#if confirming}
          <strong>{tr("Убрать снимок из галереи? Файл останется на диске.")}</strong>
          <button onclick={() => (confirming = false)} disabled={busy}>{tr("Отмена")}</button>
          <button class="remove" onclick={remove} disabled={busy}>{tr("Убрать снимок")}</button>
        {:else}
          <small>{current.width} × {current.height}, {Math.ceil(current.size / 1024)} {tr("КиБ")}</small>
          <button disabled={!ready || busy} aria-pressed={zoom} onclick={() => (zoom = !zoom)}>
            {#if zoom}<ZoomOut />{tr("Вписать")}{:else}<ZoomIn />100%{/if}
          </button>
          <button disabled={!ready || busy} onclick={() => copy(current.id)}
            title={tr("Скопировать изображение (Ctrl+C)")} aria-keyshortcuts="Control+c"><Copy />{tr("Копировать")}</button>
          <button disabled={!ready || busy} onclick={() => reveal(current.id)}
            title={tr("Показать в папке")} aria-label={tr("Показать в папке")}><FolderOpen /></button>
          <button disabled={!ready || busy} onclick={() => banner(current.id)}><Image />{tr("Сделать баннером")}</button>
          <button
            aria-label={tr("Убрать из галереи")}
            title={tr("Убрать из галереи")}
            disabled={busy}
            onclick={() => (confirming = true)}><Trash2 /></button
          >
        {/if}
      </div>
    </div>
  </dialog>
{/if}

<style>
  .gallery {
    margin-top: 24px;
  }
  .heading,
  .controls {
    display: flex;
    align-items: center;
    gap: 7px;
    flex-wrap: wrap;
  }
  .heading {
    margin-bottom: 10px;
  }
  .heading h2 {
    margin: 0 auto 0 0;
  }
  .heading button,
  .controls button {
    font-size: 13px;
  }
  .add {
    color: var(--accent);
    background: var(--soft);
  }
  .strip {
    display: grid;
    gap: 12px;
    grid-template-columns: repeat(auto-fill, minmax(168px, 1fr));
  }
  .thumb {
    display: grid;
    min-width: 0;
    gap: 6px;
    padding: 4px;
    background: var(--panel);
    border-color: var(--line);
  }
  .thumb:hover:not(:disabled) {
    border-color: var(--accent);
  }
  small {
    padding: 0 6px 3px;
    text-align: left;
  }
  .shot-menu {
    position: fixed;
    inset: auto;
    margin: 0;
    width: 252px;
    max-width: calc(100vw - 24px);
    max-height: calc(100vh - 24px);
    padding: 6px;
    border: 1px solid var(--line);
    border-radius: 12px;
    color: var(--text);
    background: var(--panel);
    box-shadow: 0 10px 38px color-mix(in srgb, var(--text) 13%, transparent);
  }
  .shot-menu::backdrop {
    background: transparent;
  }
  .shot-menu button {
    width: 100%;
    text-align: left;
    justify-content: flex-start;
    padding: 8px 10px;
    font-size: 13px;
  }
  .shot-menu .remove {
    margin-top: 5px;
    border-top: 1px solid var(--line);
  }
  .viewer {
    border: 1px solid var(--line);
    border-radius: 14px;
    padding: 12px;
    background: var(--bg);
    color: var(--text);
    width: 94vw;
    height: 92vh;
  }
  .viewer[open] {
    display: grid;
    grid-template-rows: auto minmax(0, 1fr) auto;
    gap: 8px;
  }
  .viewer::backdrop {
    background: #070916ba;
  }
  .stage {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) auto;
    grid-template-rows: minmax(0, 1fr);
    align-items: center;
    gap: 6px;
    min-height: 0;
  }
  .controls strong,
  .controls small {
    margin-right: auto;
  }
  .controls strong {
    padding-left: 8px;
  }
  .note {
    max-height: 10vh;
    overflow: auto;
    overflow-wrap: anywhere;
  }
  .remove {
    color: color-mix(in srgb, #e64250 70%, var(--text));
  }
</style>
