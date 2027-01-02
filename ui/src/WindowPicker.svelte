<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { AppWindow, RefreshCw } from "@lucide/svelte";
  import { tr } from "./i18n.svelte";

  type Entry = { title: string; width: number; height: number; minimized: boolean; pid: number };
  type Menu = { revision: number; manual: boolean; selected: number | null; rows: Entry[] };
  let { game, scaling }: { game: number; scaling: boolean } = $props();
  let dialog: HTMLDialogElement;
  let menu = $state.raw<Menu>();
  let selected = $state(-1);
  let busy = $state(false);
  let error = $state("");

  async function refresh() {
    if (busy) return;
    if (!dialog.open) dialog.showModal();
    busy = true;
    error = "";
    menu = undefined;
    try {
      menu = await invoke<Menu>("list_game_windows", { game });
      selected = menu.selected ?? -1;
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }

  async function choose() {
    if (!menu || busy || error) return;
    busy = true;
    try {
      await invoke("select_game_window", { game, revision: menu.revision, index: selected < 0 ? null : selected });
      dialog.close();
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }
</script>

<button onclick={refresh} disabled={busy} aria-haspopup="dialog"><AppWindow />{tr("Выбрать окно")}</button>
<dialog bind:this={dialog} aria-label={tr("Выбор окна игры")}>
  <h2>{tr("Выбор окна игры")}</h2>
  <p>{tr("Fluo будет использовать это окно для снимков, оверлея и масштабирования до закрытия окна.")}</p>
  {#if scaling}<p>{tr("При смене окна масштабирование отключится.")}</p>{/if}
  {#if menu}
    <fieldset disabled={busy} aria-label={tr("Выбор окна игры")}>
      <label class={{ chosen: selected === -1 }}>
        <input type="radio" name="window" value={-1} bind:group={selected} />
        {tr("Автоматически")}
      </label>
      {#each menu.rows as row, i (i)}
        <label class={{ chosen: selected === i }}>
          <input type="radio" name="window" value={i} bind:group={selected} />
          <div>
            <bdi title={row.title}>{row.title || tr("Окно без названия")}</bdi>
            <small>{row.minimized ? tr("Свёрнуто") : `${row.width} × ${row.height}`} · PID {row.pid}</small>
          </div>
        </label>
      {:else}
        <small role="status">{tr("Окна игры пока не найдены.")}</small>
      {/each}
    </fieldset>
    {#if menu.manual && menu.selected === null}<p>{tr("Выбранное окно больше не видно.")}</p>{/if}
  {:else if busy}
    <p role="status">{tr("Загрузка…")}</p>
  {/if}
  {#if error}<p role="alert">{tr(error)}</p>{/if}
  <div class="bar">
    <button onclick={refresh} disabled={busy}><RefreshCw />{tr("Обновить список")}</button>
    <button onclick={() => dialog.close()}>{tr("Отмена")}</button>
    <button class="primary" onclick={choose} disabled={!menu || busy || !!error}>{tr("Выбрать")}</button>
  </div>
</dialog>

<style>
  dialog {
    width: min(490px, 94vw);
    max-height: 90dvh;
    padding: 20px;
    background: var(--panel);
    color: var(--text);
    border: 1px solid var(--line);
    border-radius: 14px;
  }
  dialog::backdrop { background: #07091480; }
  h2 { margin: 0; }
  p, small { color: var(--muted); }
  fieldset {
    padding: 2px;
    margin: 14px 0;
    border: none;
    min-width: 0;
    max-height: 42dvh;
    overflow: auto;
  }
  label {
    display: flex;
    align-items: center;
    padding: 9px;
    gap: 12px;
    border-radius: 8px;
    cursor: pointer;
  }
  .chosen, label:hover { background: var(--soft); }
  input[type="radio"] { flex: 0 0 14px; height: 14px; margin: 0 2px; }
  label div { min-width: 0; }
  bdi { display: block; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
  button:first-child { margin-right: auto; }
</style>
