<script lang="ts">
  import { tr, locale } from "./i18n.svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { onMount, onDestroy } from "svelte";
  import { BookOpen, ExternalLink, X } from "@lucide/svelte";
  import { releaseDate } from "./vndb";
  import {
    languages,
    initialLanguage,
    matchingEditions,
    editionSummary,
    type Edition,
  } from "./editions";
  let { game, vn, refresh }: { game: number; vn: string; refresh: () => Promise<void> } = $props();
  let selected = $state<Edition | null>(null);
  let rows = $state<Edition[] | null>(null);
  let choice = $state<string | null>(null);
  let language = $state("");
  let mtl = $state(false);
  let hideTrial = $state(true);
  let token = $state("");
  let saving = $state(false);
  let error = $state("");
  let opened = $state(false);
  let opening = $state(false);
  async function openEdition() {
    if (!selected || opening) return;
    opening = true;
    error = "";
    try {
      await invoke("open_vn_entry", { game, vn, entry: selected.Id, spoilers: false });
    } catch (e) {
      error = tr(String(e));
    } finally {
      opening = false;
    }
  }
  let modal: HTMLDialogElement;
  let visible = $derived(matchingEditions(rows ?? [], language, mtl, hideTrial, selected?.Id ?? null));
  let chosen = $derived(visible.find((r) => r.Id === choice));
  const names = $derived(new Intl.DisplayNames([locale.language], { type: "language" }));
  function languageName(code: string) {
    try {
      return names.of(code) ?? code;
    } catch {
      return code;
    }
  }
  onMount(() => {
    void invoke<Edition | null>("selected_edition", { game, vn })
      .then((value) => {
        selected = value;
      })
      .catch((e) => {
        error = String(e);
      });
  });
  onDestroy(() => {
    if (token) void invoke("cancel_vn", { token }).catch(() => {});
  });
  function attach(node: HTMLDialogElement) {
    modal = node;
  }
  function show() {
    error = "";
    choice = selected?.Id ?? null;
    language = initialLanguage(rows ?? [], choice);
    opened = true;
    modal.showModal();
  }
  async function load() {
    if (token || saving) return;
    const id = crypto.randomUUID();
    token = id;
    error = "";
    try {
      const data = await invoke<Edition[]>("fetch_editions", { game, vn, token: id });
      if (token !== id) return;
      rows = data;
      choice = selected?.Id ?? null;
      language = initialLanguage(data, choice);
    } catch (e) {
      if (token === id) error = String(e);
    } finally {
      if (token === id) token = "";
    }
  }
  async function cancel() {
    if (!token) return;
    const id = token;
    try {
      await invoke("cancel_vn", { token: id });
      if (token === id) token = "";
    } catch (e) {
      error = String(e);
    }
  }
  async function apply(edition: Edition | null) {
    if (token || saving) return;
    error = "";
    saving = true;
    try {
      await invoke("choose_edition", { game, vn, id: edition?.Id ?? null });
      selected = edition;
      await refresh();
      modal.close();
    } catch (e) {
      error = String(e);
    } finally {
      saving = false;
    }
  }
</script>

<div class="edition">
  <div>
    {#if selected}
      <strong>{selected.Title} · {selected.Id}</strong>
      <small>{[releaseDate(selected.Released, locale.language, tr), editionSummary(selected, tr)].filter(Boolean).join(" · ")}</small>
    {:else}<span>{tr("Издание не выбрано")}</span>{/if}
  </div>
  {#if selected}
    <button onclick={openEdition} disabled={opening} title={tr("Открыть издание на VNDB")}
      aria-label={tr("Открыть издание на VNDB")}><ExternalLink /></button>
  {/if}
  <button onclick={show} disabled={opening}><BookOpen />{selected ? tr("Изменить издание") : tr("Выбрать издание")}</button>
</div>
{#if !opened && error}<div class="alert" role="alert">{error}</div>{/if}
<dialog
  {@attach attach}
  aria-labelledby="edition-title"
  onclose={() => (opened = false)}
  oncancel={(event) => {
    if (saving || token) event.preventDefault();
  }}
>
  <div class="rowline">
    <h2 id="edition-title">{tr("Издания VNDB ·")} {vn}</h2>
    <button
      aria-label={tr("Закрыть список изданий")}
      disabled={saving || !!token}
      onclick={() => modal.close()}><X /></button
    >
  </div>
  <p>
    {tr("Fluo запросит у VNDB до 300 изданий по номеру новеллы. Выбранное издание останется доступно без сети.")}
  </p>
  {#if token}
    <div class="rowline" role="status">
      {tr("Загрузка изданий…")}<button onclick={cancel}>{tr("Отменить запрос")}</button>
    </div>
  {:else}
    <div class="filters">
      <button onclick={load} disabled={saving}>{rows ? tr("Обновить список") : tr("Загрузить из VNDB")}</button>
      {#if rows?.length}
        <select aria-label={tr("Язык издания")} bind:value={language}>
          <option value="">{tr("Все языки")}</option>
          {#each languages(rows) as code (code)}
            <option value={code}>{languageName(code)}</option>
          {/each}
        </select>
        <label><input type="checkbox" bind:checked={mtl} />{tr("Только машинный перевод")}</label>
        <label><input type="checkbox" bind:checked={hideTrial} />{tr("Скрыть демоверсии")}</label>
      {/if}
    </div>
    {#if rows}
      <div class="list">
        {#each visible as item (item.Id)}
          <button aria-pressed={choice === item.Id} disabled={saving} onclick={() => (choice = item.Id)}>
            <strong>{item.Title} · {item.Id}{selected?.Id === item.Id ? (" " + tr("· Выбрано")) : ""}</strong>
            <small>{[releaseDate(item.Released, locale.language, tr), editionSummary(item, tr)].filter(Boolean).join(" · ")}</small>
          </button>
        {:else}
          <p>
            {rows.length
              ? tr("Измените фильтры, чтобы увидеть другие издания.")
              : tr("В VNDB нет изданий этой новеллы.")}
          </p>
        {/each}
      </div>
    {/if}
    <div class="rowline actions">
      {#if selected}<button disabled={saving} onclick={() => apply(null)}>{tr("Сбросить издание")}</button>{/if}
      {#if rows?.length}<button
          class="primary"
          disabled={saving || !chosen}
          onclick={() => chosen && apply(chosen)}>{tr("Выбрать")}</button
        >{/if}
    </div>
  {/if}
  {#if opened && error}<div role="alert" class="alert">{error}</div>{/if}
</dialog>

<style>
  .edition,
  .rowline,
  .filters,
  label {
    display: flex;
    align-items: center;
    gap: 12px;
    flex-wrap: wrap;
  }
  .edition,
  .rowline {
    justify-content: space-between;
  }
  .edition {
    border-top: 1px solid var(--line);
    margin-top: 15px;
    padding-top: 12px;
  }
  .edition div {
    flex: 1;
    min-width: 170px;
    overflow-wrap: anywhere;
  }
  .edition button,
  .filters button,
  .list button[aria-pressed="true"] {
    background: var(--soft);
    color: var(--accent);
  }
  small {
    display: block;
    line-height: 1.55;
    margin-top: 3px;
  }
  h2 {
    margin: 0;
  }
  p {
    margin: 12px 0;
  }
  dialog {
    width: min(750px, 92vw);
    max-height: 90dvh;
    padding: 22px;
    border-radius: 16px;
    border: 1px solid var(--line);
    background: var(--panel);
    color: var(--text);
    scrollbar-width: thin;
  }
  dialog::backdrop {
    background: rgb(0 0 0/0.48);
  }
  label {
    gap: 6px;
    cursor: pointer;
  }
  .list {
    margin-top: 14px;
    max-height: 44dvh;
    overflow: auto;
    display: grid;
    gap: 5px;
    scrollbar-width: thin;
  }
  .list button {
    display: block;
    text-align: left;
    overflow-wrap: anywhere;
    border: 1px solid var(--line);
    height: auto;
    padding: 10px 12px;
  }
  .list button[aria-pressed="true"] {
    border-color: var(--accent);
  }
  .actions:not(:empty),
  .alert {
    margin-top: 12px;
  }
</style>
