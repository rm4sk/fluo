<script lang="ts">
  import { tr } from "./i18n.svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { untrack } from "svelte";
  import { noteFor, releaseNote, type NoteDraft } from "./unsaved";

  let { game, vn, notes }: { game: number; vn: string; notes: Map<number, NoteDraft> } = $props();
  // This component is keyed by game and binding. A pending save keeps its editor
  // when the user leaves this page and comes back before the response arrives.
  let note = $state(untrack(() => noteFor(notes, game, vn)));
  const returning = untrack(() => note.original !== null);

  async function load() {
    if (note.busy || note.original !== null) return;
    note.busy = true;
    note.error = "";
    try {
      note.original = await invoke<string>("vn_notes", { game, vn });
      note.draft = note.original;
    } catch (e) {
      note.error = String(e);
    } finally {
      note.busy = false;
    }
  }
  async function save(expected: string | null) {
    if (note.busy || expected === null) return;
    note.busy = true;
    note.error = "";
    try {
      const text = note.draft.trim() ? note.draft.replaceAll("\r\n", "\n") : "";
      note.conflict = await invoke<string | null>("edit_vn_notes", { game, vn, expected, text });
      if (note.conflict !== null) return;
      note.original = note.draft = text;
      note.saved = true;
      releaseNote(notes, game, note);
    } catch (e) {
      note.error = String(e);
    } finally {
      note.busy = false;
    }
  }
  function discard() {
    if (note.busy) return;
    note.original = note.draft = note.conflict ?? note.original ?? "";
    note.conflict = null;
    note.saved = false;
    note.error = "";
    releaseNote(notes, game, note);
  }
</script>

<details
  open={returning}
  ontoggle={(e) => {
    if (e.currentTarget.open) void load();
  }}
>
  <summary>{tr("Заметка VNDB")}</summary>
  <p>
    {tr("Эта заметка хранится отдельно от личной. Сравнить её с записью на сайте можно в настройках аккаунта VNDB.")}
  </p>
  {#if note.original !== null}
    <textarea
      aria-label={tr("Текст заметки VNDB")}
      rows="4"
      maxlength="10000"
      id="game-vn-note"
      value={note.draft}
      disabled={note.busy}
      oninput={(event) => {
        note.saved = false;
        note.draft = event.currentTarget.value;
        if (note.draft !== note.original || note.conflict !== null) notes.set(game, note);
        else releaseNote(notes, game, note);
      }}
      onkeydown={(event) => {
        if (event.ctrlKey && event.code === "KeyS" && !event.altKey && !event.metaKey && !event.shiftKey && !event.isComposing) {
          event.preventDefault();
          if (note.conflict === null && note.draft !== note.original) void save(note.original);
        }
      }}
    ></textarea>
    {#if note.conflict !== null}
      <p role="alert">{tr("Пока вы редактировали заметку, в библиотеке сохранилась другая версия.")}</p>
      <blockquote>{note.conflict || tr("Заметка пуста.")}</blockquote>
      <div>
        <button disabled={note.busy} onclick={discard}>{tr("Использовать сохранённую версию")}</button>
        <button disabled={note.busy} onclick={() => save(note.conflict)}>{tr("Заменить моим текстом")}</button>
      </div>
    {:else}
      <div>
        <button class="primary" disabled={note.busy || note.draft === note.original} onclick={() => save(note.original)}
          >{tr("Сохранить заметку VNDB")}</button
        >
        {#if note.draft !== note.original}
          <button disabled={note.busy} onclick={discard}>{tr("Отменить правки")}</button>
        {/if}
        {#if note.saved}<small role="status">{tr("Заметка сохранена в библиотеке.")}</small>{/if}
      </div>
    {/if}
  {/if}
  {#if note.busy}<small role="status">{tr("Обработка…")}</small>{/if}
  {#if note.error}
    <p role="alert">{tr(note.error)}</p>
    {#if note.original === null}
      <button disabled={note.busy} onclick={load}>{tr("Повторить")}</button>
    {/if}
  {/if}
</details>

<style>
  details {
    margin-top: 14px;
  }
  summary {
    cursor: pointer;
    color: var(--accent);
  }
  p {
    margin: 8px 0;
  }
  blockquote {
    margin: 8px 0;
    padding-inline-start: 12px;
    border-inline-start: 2px solid var(--accent);
    max-height: 10em;
    overflow: auto;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  div {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
    margin-top: 8px;
  }
</style>
