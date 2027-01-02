<script lang="ts">
  import { onDestroy } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { Check, FileSearch, File, X } from "@lucide/svelte";
  import { fileSize } from "./locale";
  import { tr, locale } from "./i18n.svelte";
  import type { Candidate } from "./scan";

  type Detection = { candidates: Candidate[]; engine: string; confident: boolean };
  let { game, folder, exe, disabled, select }: {
    game: number;
    folder: string;
    exe: string;
    disabled: boolean;
    select: (path: string) => void;
  } = $props();

  let request = $state("");
  let result = $state.raw<Detection | null>(null);
  let issue = $state("");
  const current = $derived(exe.trim().replaceAll("/", "\\").toLowerCase());

  function stop() {
    const id = request;
    request = "";
    if (id) void invoke("cancel_launch_detection", { id }).catch(() => {});
  }
  onDestroy(stop);

  async function detect() {
    if (request || disabled) return;
    const id = crypto.randomUUID();
    request = id;
    issue = "";
    result = null;
    try {
      const found = await invoke<Detection | null>("detect_launch_files", { id, game, folder });
      if (request === id) result = found;
    } catch (reason) {
      if (request === id) issue = String(reason);
    } finally {
      if (request === id) request = "";
    }
  }

  function chosen(candidate: Candidate) {
    return candidate.relative.toLowerCase() === current;
  }
</script>

<div class="tools">
  {#if request}
    <small role="status">{tr("Идёт поиск…")}</small>
    <button onclick={stop}><X />{tr("Остановить")}</button>
  {:else}
    <button class="detect-action" onclick={detect} {disabled}>
      <FileSearch />{result || issue ? tr("Повторить поиск") : tr("Определить автоматически")}
    </button>
    {#if result}
      <small role="status">{tr("Движок")} · {tr(result.engine)}</small>
      <button onclick={() => (result = null)} title={tr("Скрыть результаты")} aria-label={tr("Скрыть результаты")}><X /></button>
    {/if}
  {/if}
</div>
{#if issue}
  <small role="alert">{tr(issue)}</small>
{:else if result}
  {#if result.candidates.length}
    <div class="matches" role="group" aria-label={tr("Результаты поиска")}>
      {#each result.candidates as candidate, i (candidate.relative)}
        <button
          aria-pressed={chosen(candidate)}
          class={{ active: chosen(candidate) }}
          {disabled}
          onclick={() => select(candidate.relative)}
        >
          {#if chosen(candidate)}<Check />{:else}<File />{/if}
          <bdi title={candidate.relative}>{candidate.relative}</bdi>
          {#if candidate.reasons.includes("возможно, служебная программа")}
            <small>{tr("Возможно, служебная программа")}</small>
          {:else if i === 0 && result.confident && candidate.score >= 0}
            <small class="pick">{tr("Выбор Fluo")}</small>
          {/if}
          <small class="size">{fileSize(locale.language, candidate.size)}</small>
        </button>
      {/each}
    </div>
  {:else}
    <small role="status">{tr("Исполняемые файлы не найдены")}</small>
  {/if}
{/if}

<style>
  .tools {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    margin-top: 5px;
    gap: 4px;
  }
  .tools button { color: var(--accent); padding: 5px 6px; gap: 6px; font-size: 13px; }
  .tools small { margin-right: auto; }
  .matches {
    padding: 4px;
    max-height: 166px;
    overflow: auto;
    scrollbar-width: thin;
    border-radius: 10px;
    border: 1px solid var(--line);
  }
  .matches button { width: 100%; text-align: left; gap: 7px; padding: 7px; }
  .matches bdi { flex: 1; min-width: 0; white-space: nowrap; text-overflow: ellipsis; overflow: hidden; }
  .matches small { max-width: 40%; font-variant-numeric: tabular-nums; }
  .matches .size { white-space: nowrap; }
  .pick { color: var(--accent); }
  small { color: var(--muted); }
  @media (max-width: 540px) {
    .matches button { display: grid; grid-template-columns: 18px minmax(0, 1fr) auto; }
    .matches small:not(.size) { grid-row: 2; grid-column: 2/-1; max-width: 100%; }
  }
</style>
