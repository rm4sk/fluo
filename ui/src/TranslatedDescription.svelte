<script lang="ts">
  import { tr } from "./i18n.svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { onMount } from "svelte";
  import { Languages, Undo2, X } from "@lucide/svelte";
  import {
    type Translation,
    type TranslationState,
    canAutoTranslate,
    caption,
    createTranslationTask,
  } from "./translation";
  let {
    game,
    vn,
    text,
    character,
    spoilers,
  }: { game: number; vn: string; text: string; character?: string; spoilers?: boolean } = $props();
  let enabled = $state(false);
  let busy = $state(false);
  let error = $state("");
  let result = $state<Translation>();
  let translated = $state(false);
  const task = createTranslationTask(invoke);

  async function translate(auto = false) {
    if (!enabled || busy) return;
    if (result) {
      translated = !translated;
      return;
    }
    error = "";
    busy = true;
    try {
      const answer = await task.run({ id: game, vndb_id: vn, character, spoilers }, auto);
      if (!answer) return;
      result = answer;
      translated = true;
      busy = false;
    } catch (e) {
      error = String(e);
      busy = false;
    }
  }
  function stop() {
    task.cancel();
    busy = false;
  }
  onMount(() => {
    let closed = false;
    void invoke<TranslationState>("translation_state")
      .then(({ prefs }) => {
        if (closed) return;
        enabled = prefs.enabled;
        if (!character && canAutoTranslate(prefs)) void translate(true);
      })
      .catch((e) => {
        if (!closed) error = String(e);
      });
    return () => {
      closed = true;
      task.cancel();
    };
  });
</script>

<p class="description">{translated && result ? result.text : text}</p>
{#if enabled}
  <div class="controls">
    {#if busy}
      <small role="status">{tr("Переводим описание…")}</small>
      <button onclick={stop}><X />{tr("Отменить перевод")}</button>
    {:else}
      <button onclick={() => translate()}>
        {#if translated}<Undo2 />{tr("Показать оригинал")}
        {:else if result}<Languages />{tr("Показать перевод")}
        {:else}<Languages />{tr("Перевести описание")}{/if}
      </button>
      {#if translated && result}<small role="status">{tr("Машинный перевод ·")} {caption(result, tr)}</small>{/if}
    {/if}
  </div>
{/if}
{#if error}<p class="alert" role="alert">{error}</p>{/if}

<style>
  .description {
    white-space: pre-line;
    line-height: 1.55;
    overflow-wrap: anywhere;
    margin: 14px 0 0;
  }
  .controls {
    display: flex;
    align-items: center;
    gap: 12px;
    flex-wrap: wrap;
    margin-top: 12px;
  }
  .controls button {
    background: var(--soft);
    color: var(--accent);
  }
  small {
    line-height: 1.5;
  }
</style>
