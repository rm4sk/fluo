<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { ArrowRight, FolderSync, X } from "@lucide/svelte";
  import { onDestroy } from "svelte";
  import { tr, locale } from "./i18n.svelte";
  import { gameCount } from "./locale";
  import type { ScanOptions } from "./scan";

  type Mapping = { from: string; to: string };
  type Plan = {
    games: Array<{ id: number; title: string; folder: Mapping; missing: boolean }>;
    roots: Mapping[];
    missing: number;
    source: string;
    destination: string;
  };
  let { open = $bindable(false), disabled, options, applied }: {
    open?: boolean;
    disabled: boolean;
    options: ScanOptions;
    applied: (next: ScanOptions) => Promise<void>;
  } = $props();

  let source = $state("");
  let destination = $state("");
  let includeRoots = $state(true);
  let allowMissing = $state(false);
  let plan = $state.raw<Plan | null>(null);
  let saving = $state(false);
  let checking = $state(false);
  let error = $state("");
  let notice = $state("");
  let ticket = "";

  function discard() {
    if (ticket) void invoke("cancel_paths", { id: ticket }).catch(() => {});
    ticket = "";
    plan = null;
    allowMissing = checking = false;
  }
  onDestroy(() => {
    if (!saving) discard();
  });

  function show(node: HTMLDialogElement) {
    node.showModal();
  }
  function begin() {
    source = options.roots.length === 1 ? options.roots[0] : "";
    destination = notice = error = "";
    includeRoots = true;
    open = true;
  }
  function close() {
    if (saving) return;
    discard();
    open = false;
  }
  async function check() {
    if (disabled || checking || saving || !source.trim() || !destination.trim()) return;
    discard();
    checking = true;
    error = "";
    const id = crypto.randomUUID();
    ticket = id;
    try {
      const result = await invoke<Plan | null>("preview_paths", {
        id, source: source.trim(), destination: destination.trim(), includeRoots,
      });
      if (ticket === id) {
        plan = result;
        if (!result) error = tr("Пути изменились. Проверьте перенос заново.");
      }
    } catch (reason) {
      if (ticket === id) error = tr(String(reason));
    } finally {
      if (ticket === id) checking = false;
    }
  }
  async function apply() {
    if (!plan || !ticket || disabled || saving || (plan.missing && !allowMissing)) return;
    saving = true;
    error = "";
    const scheduled = options.startup || options.minutes > 0;
    try {
      const next = await invoke<ScanOptions>("confirm_paths", { id: ticket, allowMissing });
      notice = tr("Пути обновлены.") + " " + gameCount(locale.language, plan.games.length) + " · " + tr("Папок поиска") + " — " + plan.roots.length;
      if (scheduled && !next.startup && !next.minutes) notice += " " + tr("Проверьте расписание поиска.");
      ticket = "";
      plan = null;
      open = false;
      await applied(next);
    } catch (reason) {
      discard();
      error = tr(String(reason));
      if (!open) notice += " " + error;
    } finally {
      saving = false;
    }
  }
</script>

<div class="row relocation">
  <div>
    <strong>{tr("Перенос библиотеки")}</strong>
    <p>{tr("Обновите пути после переноса игр на другой диск. Файлы останутся на месте.")}</p>
  </div>
  <button disabled={disabled || saving} onclick={begin}><FolderSync />{tr("Заменить пути")}</button>
</div>
{#if notice}<p role="status">{notice}</p>{/if}
{#if open}
  <dialog {@attach show} aria-labelledby="relocate-title"
    oncancel={(e) => { e.preventDefault(); close(); }}>
    <div class="top">
      <h2 id="relocate-title">{tr("Перенос библиотеки")}</h2>
      <button aria-label={tr("Закрыть")} disabled={saving} onclick={close}><X /></button>
    </div>
    {#if plan}
      <p>{tr("Проверьте новые пути. Fluo изменит только записи библиотеки и выбранные папки поиска.")}</p>
      <div class="summary">
        <strong>{gameCount(locale.language, plan.games.length)}</strong>
        <strong>{tr("Папок поиска")} — {plan.roots.length}</strong>
      </div>
      <div class="preview">
        {#each plan.games as game (game.id)}
          <div class="item">
            <strong>{game.title}</strong>
            <small>{game.folder.from}</small>
            <div class="target"><ArrowRight />{game.folder.to}</div>
            {#if game.missing}<small class="missing">{tr("Папка не найдена")}</small>{/if}
          </div>
        {/each}
        {#each plan.roots as root (root.from)}
          <div class="item">
            <strong>{tr("Папка поиска")}</strong>
            <small>{root.from}</small>
            <div class="target"><ArrowRight />{root.to}</div>
          </div>
        {/each}
      </div>
      {#if plan.missing}
        <label class="agree"><input type="checkbox" disabled={saving} bind:checked={allowMissing} />
          {tr("Заменить пути даже для недоступных папок")} ({plan.missing})
        </label>
      {/if}
      <div class="actions">
        <button disabled={saving} onclick={discard}>{tr("Назад")}</button>
        <button class="primary" disabled={disabled || saving || (plan.missing > 0 && !allowMissing)} onclick={apply}>
          {saving ? tr("Сохранение…") : tr("Применить замену")}
        </button>
      </div>
    {:else}
      <form onsubmit={(e) => { e.preventDefault(); void check(); }}>
        <label>{tr("Прежняя папка")}
          <input required disabled={checking} bind:value={source} placeholder="D:\Games" list="relocation-roots" />
        </label>
        <datalist id="relocation-roots">
          {#each options.roots as path (path)}<option value={path}></option>{/each}
        </datalist>
        <label>{tr("Новая папка")}
          <input required disabled={checking} bind:value={destination} placeholder="E:\Games" />
        </label>
        <label class="agree">
          <input disabled={checking} type="checkbox" bind:checked={includeRoots} />{tr("Обновить также папки поиска")}
        </label>
        <div class="actions">
          <button type="button" onclick={close}>{tr("Отмена")}</button>
          <button class="primary" disabled={disabled || checking || !source.trim() || !destination.trim()} type="submit">
            {checking ? tr("Проверяем пути…") : tr("Проверить пути")}
          </button>
        </div>
      </form>
    {/if}
    {#if error}<div class="alert" role="alert">{error}</div>{/if}
  </dialog>
{/if}

<style>
  .relocation, .top, .actions, .agree, .target, .summary { display: flex; align-items: center; gap: 10px; }
  .relocation, .top { justify-content: space-between; }
  .relocation { margin: 12px 0; flex-wrap: wrap; }
  .relocation div { flex: 1 1 270px; }
  .relocation p { margin: 3px 0 0; }
  dialog {
    width: min(590px, 92vw);
    max-height: 90dvh;
    padding: 22px;
    background: var(--panel);
    border: 1px solid var(--line);
    border-radius: 16px;
    color: var(--text);
    overflow: auto;
    overflow-wrap: anywhere;
  }
  dialog::backdrop { background: rgb(0 0 0 / 0.48); }
  h2 { font-size: 19px; margin: 0; }
  .actions { justify-content: flex-end; flex-wrap: wrap; margin-top: 16px; }
  .top { margin-bottom: 14px; }
  .summary { gap: 22px; }
  form, label, .item { display: grid; gap: 6px; min-width: 0; }
  form { gap: 12px; grid-template-columns: minmax(0, 1fr); }
  form button { padding: 8px 12px; }
  input:not([type="checkbox"]) { width: 100%; min-width: 0; }
  .preview { margin: 10px 0 14px; max-height: 34dvh; overflow: auto; background: var(--input); border-radius: 10px; }
  .item { padding: 12px; gap: 2px; }
  .item + .item { border-top: 1px solid var(--line); }
  .target { color: var(--accent); }
  .target :global(svg) { flex-shrink: 0; }
  .missing { font-weight: 650; color: var(--text); }
  .alert { margin-top: 12px; }
</style>
