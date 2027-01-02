<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { Trash2 } from "@lucide/svelte";
  import { tr, locale } from "./i18n.svelte";
  import { duration } from "./locale";
  import { sessionRate } from "./playback";

  type Session = {
    id: number;
    game_id: number;
    start: string;
    end: string | null;
    seconds: number;
    chars_read: number;
    lines_read: number;
    state: number;
  };
  let { rows, refresh }: { rows: Session[]; refresh: () => Promise<void> } = $props();
  let selected = $state.raw<Session | null>(null);
  let busy = $state(false);
  let error = $state("");
  let playing = $derived(rows.some((s) => s.state === 0));
  const when = (s: Session) => new Date(s.start).toLocaleString(locale.language);
  const format = (seconds: number) => duration(locale.language, seconds);

  function show(node: HTMLDialogElement) {
    node.showModal();
  }
  async function remove() {
    if (!selected || busy || playing) return;
    busy = true;
    error = "";
    try {
      await invoke("remove_session", { expected: selected });
    } catch (reason) {
      error = tr(String(reason));
    } finally {
      selected = null;
      await refresh().catch((reason) => { error ||= tr(String(reason)); });
      busy = false;
    }
  }
</script>

<h2>{tr("История сессий")}</h2>
{#if error}<div class="alert" role="alert">{error}</div>{/if}
{#each rows as s (s.id)}
  <div class="row history-row">
    <div>
      {when(s)}
      {#if s.state === 2}<small> {tr("· Восстановлена")}</small>
      {:else if s.state === 0}<small> {tr("· Идёт")}</small>{/if}
    </div>
    <span>
      {s.chars_read.toLocaleString(locale.language)} {tr("симв. ·")} {s.lines_read.toLocaleString(locale.language)} {tr("стр.")}
      {#if sessionRate(s.seconds, s.chars_read)}
        · {sessionRate(s.seconds, s.chars_read)?.toLocaleString(locale.language)} {tr("симв/ч")}
      {/if}
    </span>
    <strong>{format(s.seconds)}</strong>
    {#if s.state === 1 || s.state === 2}
      <button disabled={busy || playing} aria-label={tr("Удалить сессию") + " " + when(s)}
        title={playing ? tr("Дождитесь окончания игры") : tr("Удалить сессию")}
        onclick={() => { error = ""; selected = { ...s }; }}>
        <Trash2 />
      </button>
    {/if}
  </div>
{:else}
  <p>{tr("Сессий пока нет")}</p>
{/each}

{#if selected}
  <dialog {@attach show} aria-labelledby="remove-session-title"
    oncancel={(event) => { if (busy) event.preventDefault(); else selected = null; }}>
    <h3 id="remove-session-title">{tr("Удалить сессию?")}</h3>
    <div>{when(selected)} · {format(selected.seconds)}</div>
    <p>{tr("Fluo пересчитает время игры и количество прочитанных символов. Вернуть запись из истории нельзя.")}</p>
    {#if playing}<p role="status">{tr("Дождитесь окончания игры")}</p>{/if}
    <div class="actions">
      <button disabled={busy} onclick={() => (selected = null)}>{tr("Отмена")}</button>
      <button class="primary" disabled={busy || playing} onclick={remove}><Trash2 />{tr("Удалить сессию")}</button>
    </div>
  </dialog>
{/if}

<style>
  .history-row { gap: 12px; flex-wrap: wrap; }
  .history-row span { flex-wrap: wrap; }
  .history-row button { padding: 8px; }
  dialog {
    width: min(410px, 92vw);
    padding: 22px;
    background: var(--panel);
    border: 1px solid var(--line);
    border-radius: 16px;
    color: var(--text);
  }
  h3 { margin: 0 0 14px; }
  dialog::backdrop { background: rgb(0 0 0 / 0.48); }
  .actions { display: flex; flex-wrap: wrap; gap: 10px; justify-content: flex-end; margin-top: 20px; }
</style>
