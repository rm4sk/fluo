<script lang="ts">
  import { onDestroy } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { ChevronRight, FilePlus2, FolderOpen, FolderSearch, TriangleAlert, X } from "@lucide/svelte";
  import { tr } from "./i18n.svelte";
  import type { Game } from "./catalog";
  import { folderChoice, type FolderPlan } from "./scan";

  let { game, playing, close, file, applied }: {
    game: Game | null;
    playing: boolean;
    close: () => void;
    file: () => void;
    applied: (id: number) => void;
  } = $props();

  let request = "";
  let plan = $state.raw<FolderPlan | null>(null);
  let exe = $state<number | null>(null);
  let confirmed = $state(false);
  let choosing = $state(false);
  let saving = $state(false);
  let error = $state("");
  const ready = $derived(plan && folderChoice(plan, exe, confirmed) && !playing && !saving && !choosing);

  function cancel() {
    const id = request;
    request = "";
    if (id) void invoke("cancel_game_folder", { id }).catch(() => {});
  }
  onDestroy(cancel);

  async function pick() {
    if (choosing || saving || playing) return;
    cancel();
    const id = crypto.randomUUID();
    request = id;
    choosing = true;
    error = "";
    plan = null;
    confirmed = false;
    exe = null;
    try {
      const result = await invoke<FolderPlan | null>("pick_game_folder", { id, game: game?.id ?? null });
      if (request !== id) return;
      if (!result) {
        request = "";
        return;
      }
      plan = result;
      exe = result.suggested;
    } catch (reason) {
      if (request === id) error = String(reason);
    } finally {
      if (request === id || !request) choosing = false;
    }
  }

  async function apply() {
    if (!ready || !request) return;
    saving = true;
    error = "";
    try {
      const gameId = await invoke<number>("apply_game_folder", { id: request, exe });
      request = "";
      applied(gameId);
    } catch (reason) {
      error = String(reason);
    } finally {
      saving = false;
    }
  }

  function show(node: HTMLDialogElement) {
    node.showModal();
  }
</script>

<dialog
  {@attach show}
  aria-labelledby="folder-title"
  oncancel={(event) => { if (saving) event.preventDefault(); }}
  onclose={close}
>
  <div class="top">
    <h2 id="folder-title">{game ? tr("Изменить папку игры") : tr("Добавить игру")}</h2>
    <button aria-label={tr("Закрыть")} disabled={saving} onclick={close}><X /></button>
  </div>
  <div class="content">
    {#if game}
      <h3>{game.title}</h3>
      <p class="path">{plan?.previous ?? game.folder}</p>
      <p>{tr("Изменится только путь в библиотеке. Файлы останутся на месте, история и заметки сохранятся.")}</p>
    {/if}
    {#if choosing}
      <p role="status">{tr("Проверяем папку игры…")}</p>
    {:else if plan}
      <div class="target">
        <FolderOpen />
        <div>
          <strong>{game ? tr("Новая папка") : plan.title}</strong>
          <p class="path">{plan.folder}</p>
        </div>
      </div>
      {#if plan.candidates.length}
        <label class="picker">
          {tr("Исполняемый файл")}
          <select bind:value={exe} disabled={saving}>
            {#if plan.suggested === null}<option value={null} disabled>{tr("Выберите файл .exe")}</option>{/if}
            {#each plan.candidates as candidate, i (candidate.relative)}
              <option value={i}>{candidate.relative}</option>
            {/each}
          </select>
        </label>
        {#if game && plan.previous_exe && exe !== null && plan.previous_exe !== plan.candidates[exe]?.relative}
          <small>{tr("Прежний файл запуска")} · {plan.previous_exe}</small>
        {/if}
      {:else}
        <div class="warning"><TriangleAlert />
          <p>{tr("Файл запуска не найден. Его можно указать позже в настройках запуска.")}</p>
        </div>
        <label class="empty-choice">
          <input type="checkbox" disabled={saving} bind:checked={confirmed} />
          {tr("Сохранить папку без файла запуска")}
        </label>
      {/if}
    {:else}
      {#if !game}
        <button class="method" onclick={file}>
          <FilePlus2 /><div><strong>{tr("Выбрать файл .exe")}</strong><small>{tr("Если известен файл запуска игры")}</small></div>
          <ChevronRight />
        </button>
      {/if}
      <button class="method" onclick={pick} disabled={playing}>
        <FolderSearch /><div><strong>{tr("Выбрать папку")}</strong><small>{tr("Fluo найдёт файлы запуска внутри папки")}</small></div>
        <ChevronRight />
      </button>
    {/if}
    {#if playing}<p role="status">{tr("Завершите игру перед сменой папки.")}</p>{/if}
    {#if error}<div class="alert" role="alert">{tr(error)}</div>{/if}
  </div>
  {#if plan || choosing || game}
    <div class="actions">
      {#if plan}
        <button disabled={saving || playing} onclick={pick}>{tr("Другая папка")}</button>
      {/if}
      <button disabled={saving} onclick={close}>{tr("Отмена")}</button>
      {#if plan}
        <button class="primary" disabled={!ready} onclick={apply}>
          {saving ? tr("Сохранение…") : game ? tr("Сохранить путь") : tr("Добавить игру")}
        </button>
      {/if}
    </div>
  {/if}
</dialog>

<style>
  dialog {
    width: min(490px, 92vw);
    max-height: 90dvh;
    padding: 20px;
    background: var(--panel);
    border: 1px solid var(--line);
    border-radius: 16px;
    color: var(--text);
  }
  dialog[open] {
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  dialog::backdrop {
    background: rgb(0 0 0 / 0.48);
  }
  .top, .actions, .warning, .empty-choice, .target {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .top { justify-content: space-between; }
  h2, h3, p { margin: 0; }
  h3, strong, .picker { font-weight: 600; color: var(--text); }
  p, .empty-choice { font-size: 13px; }
  .content {
    display: grid;
    gap: 10px;
    overflow: auto;
    overflow-wrap: anywhere;
    grid-template-columns: minmax(0, 1fr);
    padding: 4px;
    margin: -4px;
  }
  .method, .target {
    border: 1px solid var(--line);
    padding: 13px;
    gap: 13px;
    text-align: left;
    color: var(--accent);
  }
  .method div, .target div { flex: 1; min-width: 0; }
  .target { border-radius: 10px; background: var(--input); }
  .method small, .path { display: block; margin-top: 3px; }
  .method :global(svg:first-child), .target :global(svg) { width: 21px; height: 21px; }
  .picker select { display: block; width: 100%; margin-top: 6px; font-weight: 400; }
  .warning { color: var(--accent); }
  .actions { justify-content: flex-end; flex-wrap: wrap; gap: 5px; }
  .actions button:first-child:nth-last-child(3) { margin-right: auto; }
</style>
