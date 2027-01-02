<script lang="ts">
  import { fileSize } from "./locale";
  import { tr, locale } from "./i18n.svelte";
  import { onDestroy, onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { HardDrive, RefreshCw, X } from "@lucide/svelte";
  import { cachedSize, rememberSize, type DiskGame, type Measurement } from "./disk";

  let { game }: { game?: DiskGame } = $props();
  let id = $state(0);
  let result = $state.raw<Measurement | null>(null);
  let error = $state("");
  let cancelled = $state(false);
  async function start() {
    if (id) return;
    const request = crypto.getRandomValues(new Uint32Array(1))[0] || 1;
    id = request;
    error = "";
    cancelled = false;
    result = null;
    const target = game;
    if (target) rememberSize(target, null);
    try {
      const info = await invoke<Measurement | null>("disk_usage", { id: request, game: target?.id ?? null });
      if (id === request) {
        if (target) rememberSize(target, info);
        result = info;
        cancelled = !info;
      }
    } catch (reason) {
      if (id === request) error = tr(String(reason));
    } finally {
      if (id === request) id = 0;
    }
  }
  function stop() {
    if (!id) return;
    const request = id;
    id = 0;
    cancelled = true;
    void invoke("cancel_disk_usage", { id: request }).catch(() => {});
  }
  onMount(() => {
    if (!game) return;
    result = cachedSize(game);
    if (!result) void start();
  });
  onDestroy(stop);
</script>

{#if game}
  <div class="game-size">
    <span role="status">
      {#if id}{tr("Подсчёт размера…")}
      {:else if cancelled}{tr("Подсчёт отменён.")}
      {:else if result}
        {tr("Размер на диске")} <b>{fileSize(locale.language, result.game_bytes)}</b>
        {#if result.skipped}{tr("· Пропущено недоступных файлов и папок —")} {result.skipped}{/if}
      {/if}
    </span>
    {#if error}<span role="alert">{error}</span>{/if}
    {#if id}
      <button onclick={stop} title={tr("Отменить")} aria-label={tr("Отменить")}><X /></button>
    {:else}
      <button onclick={start} title={tr("Пересчитать")} aria-label={tr("Пересчитать")}><RefreshCw /></button>
    {/if}
  </div>
{:else}
  <div class="panel disk">
    <div>
      <h2><HardDrive />{tr("Место на диске")}</h2>
      <div role="status">
        {#if id}{tr("Подсчёт размера папок…")}
        {:else if cancelled}{tr("Подсчёт отменён.")}
        {:else if result}
          {tr("Игры")} <b>{fileSize(locale.language, result.game_bytes)}</b> {tr("· Все скриншоты")} <b>{fileSize(locale.language, result.screenshot_bytes)}</b>
          <small
            >{tr("Папок игр —")} {result.roots}{result.skipped
              ? (" " + tr("· Пропущено недоступных файлов и папок —") + " ") + result.skipped
              : ""}</small
          >
        {:else}
          {tr("Учитываются папки игр и все снимки из папки Screenshots. Вложенные папки игр считаются один раз.")}
        {/if}
      </div>
      {#if error}<div class="alert" role="alert">{error}</div>{/if}
    </div>
    {#if id}
      <button onclick={stop}>{tr("Отменить")}</button>
    {:else}
      <button class="active" onclick={start}>{result ? tr("Пересчитать") : tr("Посчитать размер")}</button>
    {/if}
  </div>
{/if}

<style>
  .game-size {
    display: flex;
    align-items: center;
    gap: 5px;
    font-size: 13px;
    color: var(--sub);
    max-width: 100%;
    overflow-wrap: anywhere;
  }
  .game-size :global(svg) {
    width: 14px;
    height: 14px;
  }
  .disk {
    margin-top: 12px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
    font-size: 13px;
    color: var(--sub);
  }
  .disk > div {
    flex: 1;
    min-width: min(100%, 250px);
  }
  h2 {
    color: var(--text);
    font-size: 16px;
    margin: 0 0 8px;
  }
  b {
    font-weight: 600;
    color: var(--text);
  }
  small {
    display: block;
    margin-top: 3px;
  }
</style>
