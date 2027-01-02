<script lang="ts">
  import { getAbortSignal } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { TriangleAlert } from "@lucide/svelte";
  import type { LaunchOptions } from "./playback";
  import { tr } from "./i18n.svelte";

  type Preview = {
    architecture: "x86" | "x64" | "ARM64" | null;
    tool: "Locale Emulator" | "Locale Remulator" | "Ntleas" | null;
    warning: string | null;
  };

  let { game, options }: { game: number; options: LaunchOptions } = $props();

  // Coalesce typing before crossing IPC. The await block observes only the latest promise.
  async function check(id: number, draft: LaunchOptions, signal: AbortSignal) {
    await new Promise((resolve) => setTimeout(resolve, 220));
    if (signal.aborted) return null;
    return invoke<Preview>("preview_locale", { game: id, options: draft });
  }
  const report = $derived(check(game, $state.snapshot(options), getAbortSignal()));
</script>

<div class="locale-info" role="status" aria-live="polite">
  {#await report}
    {tr("Проверка локали…")}
  {:then result}
    {#if result}
      <div class="summary">
        {result.architecture ?? tr("Архитектура не определена")} · {options.locale}{#if result.tool} · <b>{result.tool}</b>{/if}
      </div>
      {#if result.warning}
        <span class="warning"><TriangleAlert />{tr(result.warning)}</span>
      {:else}
        {#if options.wrapper.trim()}<span class="note">{tr("Обёртка при эмуляции отключена.")}</span>{/if}
        {#if result.tool === "Ntleas"}<span class="note">{tr("Ntleas использует свои параметры вместо аргументов игры.")}</span>{/if}
      {/if}
    {/if}
  {:catch error}
    <span class="warning"><TriangleAlert />{tr(String(error))}</span>
  {/await}
</div>

<style>
  .locale-info { margin-top: 7px; color: var(--muted); font-size: 13px; overflow-wrap: anywhere; }
  .summary { text-wrap: pretty; }
  b { color: var(--accent); white-space: nowrap; }
  .note { display: block; margin-top: 3px; }
  .warning { display: flex; align-items: flex-start; gap: 6px; margin-top: 4px; color: var(--text); }
  .warning :global(svg) { flex-shrink: 0; color: var(--accent); }
</style>
