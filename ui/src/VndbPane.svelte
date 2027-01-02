<script lang="ts">
  import { tr, locale } from "./i18n.svelte";
  import EditionPicker from "./EditionPicker.svelte";
  import TranslatedDescription from "./TranslatedDescription.svelte";
  import VnNotes from "./VnNotes.svelte";
  import type { NoteDraft } from "./unsaved";
  import VnArtwork from "./VnArtwork.svelte";
  import type { ArtReport } from "./maintenance";
  import { invoke } from "@tauri-apps/api/core";
  import { onMount, onDestroy, untrack } from "svelte";
  import { Search, Database, RefreshCw, X, Unlink, Link2, ExternalLink } from "@lucide/svelte";
  import type { Game } from "./catalog";
  import { binding, candidateSubtitle, duration, novelRows, releaseDate, type Candidate, type Novel } from "./vndb";

  import { canReview, fields, type SyncField, type VnAccount } from "./account";

  let { game, changed, openAccount, notes }: {
    game: Game;
    notes: Map<number, NoteDraft>;
    changed: () => Promise<void>;
    openAccount: () => void;
  } = $props();
  const syncStates = $derived({
    unknown: tr("Нужна сверка"),
    synced: tr("Синхронизировано"),
    failed: tr("Ошибка отправки"),
    pending: tr("В очереди"),
    conflict: tr("Требует решения"),
  });
  type Summary = { removed: true; unconfirmed?: boolean } | {
    removed: false;
    last: string | null;
    fields: Record<SyncField, keyof typeof syncStates>;
  };
  const syncFields: SyncField[] = ["status", "vote", "notes"];
  const operations = $derived({
    "add+patch": tr("Добавление в список"),
    patch: tr("Обновление записи"),
    import: tr("Загрузка из VNDB"),
    resolve: tr("Выбор данных Fluo"),
    delete: tr("Удаление из списка"),
  });
  type SyncEvent = { time: string; action: keyof typeof operations; ok: boolean; field?: SyncField };
  let historyOpen = $state(false);
  let historyAttempt = $state(0);
  let syncOpen = $state(false);
  let syncAttempt = $state(0);
  let resetDialog: HTMLDialogElement;
  let resetting = $state(false);
  let resetError = $state("");
  let deletingEntry = $state(false);
  let deleteError = $state("");

  async function removeEntry(user: string | null) {
    const vn = game.vndb_id;
    if (!user || !vn || deletingEntry || resetting || busy) return;
    deletingEntry = true;
    deleteError = "";
    try {
      // The desktop command confirms the current binding in a native dialog.
      const deleted = await invoke<boolean>("remove_vn_from_list", { game: game.id, vn, user });
      if (deleted && game.vndb_id === vn) syncAttempt++;
    } catch (reason) {
      if (game.vndb_id === vn) {
        deleteError = String(reason);
        syncAttempt++;
      }
    } finally {
      deletingEntry = false;
    }
  }

  async function resetSync(mode: "resume" | "recheck") {
    const vn = game.vndb_id;
    if (!vn || resetting || !resetDialog.open) return;
    resetting = true;
    resetError = "";
    try {
      await invoke("reset_vn_sync", { game: game.id, vn, mode });
      if (game.vndb_id === vn) {
        deleteError = "";
        resetDialog.close();
        syncAttempt++;
      }
    } catch (reason) {
      resetError = String(reason);
    } finally {
      resetting = false;
    }
  }
  let dialog: HTMLDialogElement;
  let modal = $state(false);
  function mountDialog(node: HTMLDialogElement) {
    dialog = node;
  }
  let info = $state<Novel | null>(null);
  const rows = $derived(info ? novelRows(info, game.metadata, locale.language, tr) : []);
  let query = $state(untrack(() => game.title));
  let language = $state("keep");
  let list = $state<Candidate[] | null>(null);
  let choice = $state<Candidate | null>(null);
  let error = $state("");
  let busy = $state("");
  let token = "";
  let confirmRemoval = $state(false);
  let blockedNote = $state<NoteDraft | undefined>();
  let onlineResults = $state(false);
  let opening = $state(false);

  async function openPage() {
    if (!game.vndb_id || busy || opening) return;
    opening = true;
    error = "";
    try {
      await invoke("open_game_vndb", { game: game.id });
    } catch (e) {
      error = tr(String(e));
    } finally {
      opening = false;
    }
  }

  async function load() {
    const id = game.vndb_id;
    const value = id ? await invoke<Novel | null>("vn_info", { id }) : null;
    if (game.vndb_id === id) info = value;
  }
  onMount(reload);
  export function reload() {
    void load().catch((e) => {
      error = String(e);
    });
  }
  onDestroy(() => {
    if (token) void invoke("cancel_vn", { token }).catch(() => {});
  });
  export function refreshEntry() {
    if (busy || !game.vndb_id) return;
    language = "keep";
    connect({ id: game.vndb_id, cached: false });
  }
  export function open(removing = false) {
    if (busy) return;
    error = "";
    blockedNote = notes.get(game.id);
    if (blockedNote) return;
    list = null;
    choice = null;
    language = "keep";
    query = game.title;
    confirmRemoval = removing;
    modal = true;
    dialog.showModal();
  }
  async function task(label: string, work: (id: string) => Promise<void>) {
    if (busy) return;
    const id = crypto.randomUUID();
    busy = label;
    token = id;
    error = "";
    try {
      await work(id);
    } catch (e) {
      if (token === id) error = String(e);
    } finally {
      if (token === id) {
        busy = "";
        token = "";
      }
    }
  }
  async function cancel() {
    const job = token;
    if (!job) return;
    try {
      await invoke("cancel_vn", { token: job });
      if (job === token) {
        token = "";
        busy = "";
      }
    } catch (e) {
      error = String(e);
    }
  }
  function search(online: boolean) {
    list = null;
    choice = null;
    onlineResults = online;
    void task(online ? tr("Запрос к VNDB…") : tr("Поиск в библиотеке…"), async (id) => {
      const rows = await invoke<Candidate[]>("find_vn", { query, online, token: id });
      if (token === id) list = rows;
    });
  }
  function connect(row: Pick<Candidate, "id" | "cached">) {
    const key = game.id;
    void task(row.cached ? tr("Сохранение…") : tr("Загрузка сведений…"), async (id) => {
      const art = await invoke<ArtReport>("bind_vn", { ...binding(game, row, language), token: id });
      dialog.close();
      await changed();
      if (game.id === key && game.vndb_id === row.id) {
        await load();
        if (art.failed) error = tr("Сведения сохранены. Повторите загрузку в разделе «Изображения VNDB».");
      }
    });
  }
  async function remove() {
    if (!game.vndb_id || busy) return;
    const key = game.id;
    busy = tr("Сохранение…");
    error = "";
    try {
      await invoke("unbind_vn", { game: key, expected: game.vndb_id });
      info = null;
      dialog.close();
      await changed();
    } catch (e) {
      error = String(e);
    } finally {
      busy = "";
    }
  }
</script>

<section class="panel vn" aria-label={tr("Данные VNDB")}>
  <div class="top">
    <h3>
      VNDB {#if game.vndb_id}<span>{game.vndb_id}</span>{/if}
    </h3>
    <div class="actions">
      {#if game.vndb_id}
        <button disabled={!!busy || opening} onclick={openPage}><ExternalLink />{tr("Открыть на VNDB")}</button>
        <button
          disabled={!!busy || deletingEntry}
          onclick={refreshEntry}><RefreshCw />{tr("Обновить из VNDB")}</button
        >
        <button disabled={!!busy || deletingEntry} onclick={() => open(true)}><Unlink />{tr("Отвязать")}</button>
      {/if}
      <button class="accent" disabled={!!busy || deletingEntry} onclick={() => open()}
        ><Link2 />{game.vndb_id ? tr("Изменить привязку") : tr("Найти запись VNDB")}</button
      >
    </div>
  </div>
  {#if busy && !modal}
    <div class="actions" role="status">{busy}<button onclick={cancel}>{tr("Отменить запрос")}</button></div>
  {/if}
  {#if error && !modal}<div class="alert" role="alert">{error}</div>{/if}
  {#if blockedNote && blockedNote === notes.get(game.id)}
    <p class="alert" role="alert">{tr("Сначала сохраните или отмените правки в заметке VNDB.")}</p>
  {/if}
  {#if info}
    <h4>
      {info.title}{#if info.alt && info.alt !== info.title}
        · {info.alt}{/if}
    </h4>
    <small
      >{[
        releaseDate(info.released, locale.language, tr),
        info.developers.join(", "),
        info.rating != null ? (info.rating / 10).toLocaleString(locale.language, { maximumFractionDigits: 2 }) + " / 10" : null,
        duration(info.length, info.lengthCategory, locale.language, tr),
        info.age === 0 ? tr("Для всех") : info.age != null ? info.age + "+" : null,
      ]
        .filter(Boolean)
        .join(" · ")}</small
    >
    {#if info.description && game.vndb_id}
      {#key game.vndb_id + ":" + info.description}
        <TranslatedDescription game={game.id} vn={game.vndb_id} text={info.description} />
      {/key}
    {/if}
    {#if rows.length}
      <details>
        <summary>{tr("Сведения об игре")}</summary>
        <dl>
          {#each rows as [label, value] (label)}
            <dt>{label}</dt>
            <dd>{value}</dd>
          {/each}
        </dl>
      </details>
    {/if}
    {#if game.vndb_id}
      {#key game.vndb_id}
        <div class="actions">
          <VnArtwork
            game={game.id}
            vn={game.vndb_id}
            disabled={!!busy}
            refresh={changed}
          />
        </div>
      {/key}
    {/if}
  {:else if !game.vndb_id && game.identify_state === 2}
    <p>{tr("Нужен ваш выбор. Откройте поиск VNDB и проверьте название игры перед привязкой.")}</p>
  {:else if !game.vndb_id && game.identify_state === 3}
    <p>{tr("Совпадений нет. Попробуйте другое название или идентификатор VNDB.")}</p>
  {:else if game.vndb_id && !busy}
    <p>{tr("Нет сохранённых сведений. Для загрузки нажмите «Обновить из VNDB».")}</p>
  {/if}
  {#if game.vndb_id}
    {#key game.vndb_id}
      <VnNotes game={game.id} vn={game.vndb_id} {notes} />
      <details class="game-sync" bind:open={syncOpen} ontoggle={(e) => {
        if (!e.currentTarget.open) historyOpen = false;
      }}>
        <summary>{tr("Синхронизация этой игры")}</summary>
        {#if syncOpen}
          <p>{tr("Сохранённые данные Fluo. Для сверки с сайтом откройте настройки аккаунта.")}</p>
          {#key syncAttempt}
            {#await invoke<Summary>("vn_sync_summary", { game: game.id, vn: game.vndb_id })}
              <small role="status">{tr("Загрузка…")}</small>
            {:then sync}
              {#if sync.removed}
                {#if sync.unconfirmed}
                  <p class="alert" role="alert">
                    {tr("VNDB не подтвердила удаление. Синхронизация игры приостановлена. Проверьте личный список на сайте.")}
                  </p>
                {:else}
                  <p role="status">{tr("Запись удалена из списка VNDB.")}</p>
                {/if}
              {:else}
                <dl>
                  {#each syncFields as field (field)}
                    <dt>{tr(fields[field])}</dt>
                    <dd>{syncStates[sync.fields[field]]}</dd>
                  {/each}
                  <dt>{tr("Последняя успешная синхронизация")}</dt>
                  <dd>{sync.last ? new Date(sync.last).toLocaleString(locale.language) : "—"}</dd>
                </dl>
              {/if}
              {#if sync.removed || sync.last || Object.values(sync.fields).some(value => value !== "unknown")}
                <button disabled={resetting || deletingEntry} onclick={() => {
                  resetError = "";
                  resetDialog.showModal();
                }}>{sync.removed ? tr("Возобновить синхронизацию") : tr("Сверить заново с VNDB")}</button>
                <dialog
                  {@attach (node) => { resetDialog = node; }}
                  aria-labelledby="reset-sync-title"
                  oncancel={(event) => { if (resetting) event.preventDefault(); }}
                >
                  <h2 id="reset-sync-title">
                    {sync.removed ? tr("Возобновить синхронизацию этой игры?") : tr("Сверить игру с VNDB заново?")}
                  </h2>
                  <p>{game.title} · {game.vndb_id}</p>
                  {#if sync.removed}
                    <p>{tr("Fluo сбросит прежнюю очередь этой игры. При включённой автосинхронизации игра может вернуться в список VNDB.")}</p>
                  {:else}
                    <p>{tr("Fluo очистит очередь и результаты сверки этой игры. Статус, оценка и заметка сохранятся. Если автосинхронизация выключена, запустите сравнение в настройках аккаунта.")}</p>
                  {/if}
                  {#if resetError}<p class="alert" role="alert">{tr(resetError)}</p>{/if}
                  <div class="actions">
                    <button disabled={resetting} onclick={() => resetDialog.close()}>{tr("Отмена")}</button>
                    <button
                      disabled={resetting}
                      class="primary"
                      onclick={() => resetSync(sync.removed ? "resume" : "recheck")}
                    >{sync.removed ? tr("Возобновить") : tr("Сбросить сверку")}</button>
                  </div>
                </dialog>
              {/if}
              {#if !sync.removed}
                {#if deleteError}<p class="alert" role="alert">{tr(deleteError)}</p>{/if}
                {#await invoke<VnAccount>("vn_account_status") then account}
                  {#if canReview(account)}
                    <button
                      disabled={deletingEntry || resetting || !!busy}
                      onclick={() => removeEntry(account.id)}
                    >{deletingEntry ? tr("Обработка…") : tr("Удалить из личного списка VNDB…")}</button>
                  {/if}
                {:catch reason}
                  <p class="alert" role="alert">{tr(String(reason))}</p>
                {/await}
              {/if}
              <button aria-expanded={historyOpen} onclick={() => historyOpen = !historyOpen}>
                {tr("Последние операции")}
              </button>
              {#if historyOpen}
                {#key historyAttempt}
                  {#await invoke<SyncEvent[]>("vn_sync_activity", { game: game.id, vn: game.vndb_id })}
                    <small role="status">{tr("Загрузка…")}</small>
                  {:then events}
                    {#if events.length}
                      <ol class="sync-history">
                        {#each events as event, index (index)}
                          <li>
                            <time datetime={event.time}>{new Date(event.time).toLocaleString(locale.language, {
                              dateStyle: "short", timeStyle: "short",
                            })}</time>
                            <span>{operations[event.action]}{#if event.field} · {tr(fields[event.field])}{/if}</span>
                            <span class={{ failed: !event.ok }}>{event.ok ? tr("Выполнено") : tr("Ошибка")}</span>
                          </li>
                        {/each}
                      </ol>
                    {:else}
                      <p>{tr("В журнале пока нет операций по этой игре.")}</p>
                    {/if}
                  {:catch reason}
                    <div class="alert" role="alert">
                      {tr(String(reason))}
                      <button onclick={() => historyAttempt++}>{tr("Повторить")}</button>
                    </div>
                  {/await}
                {/key}
              {/if}
            {:catch reason}
              <div class="alert" role="alert">
                {tr(String(reason))}
                <button onclick={() => syncAttempt++}>{tr("Повторить")}</button>
              </div>
            {/await}
          {/key}
          <button class="accent" disabled={deletingEntry} onclick={openAccount}>{tr("Аккаунт VNDB")}</button>
        {/if}
      </details>
      <EditionPicker game={game.id} vn={game.vndb_id} refresh={changed} />
    {/key}
  {/if}
</section>

<dialog
  {@attach mountDialog}
  onclose={() => (modal = false)}
  aria-labelledby="vn-title"
  oncancel={(event) => {
    if (busy) event.preventDefault();
  }}
>
  <div class="top">
    <h2 id="vn-title">{confirmRemoval ? tr("Отвязать запись VNDB?") : tr("Поиск игры")}</h2>
    <button aria-label={tr("Закрыть окно VNDB")} disabled={!!busy} onclick={() => dialog.close()}><X /></button
    >
  </div>
  {#if confirmRemoval}
    <p>
      {tr("У игры «")}{game.title}{tr("» исчезнет связь с")} {game.vndb_id} {tr("и выбранным изданием. Название, файлы и история сохранятся.")}
    </p>
    <div class="actions">
      <button disabled={!!busy} onclick={() => dialog.close()}>{tr("Отмена")}</button>
      <button class="primary" disabled={!!busy} onclick={remove}>{tr("Отвязать запись")}</button>
    </div>
  {:else}
    <label for="vn-query">{tr("Название, номер или ссылка на VNDB")}</label>
    <input
      id="vn-query"
      disabled={!!busy}
      bind:value={query}
      oninput={() => {
        choice = null;
        list = null;
      }}
    />
    <div class="actions">
      <button class="accent" disabled={!!busy} onclick={() => search(false)}
        ><Database />{tr("В сохранённых")}</button
      >
      <button disabled={!!busy || !query.trim()} onclick={() => search(true)}
        ><Search />{tr("Искать в VNDB")}</button
      >
    </div>
    <small
      >{tr("Поиск в VNDB отправляет введённый запрос. Для работы без сети выберите «В сохранённых». Пустое поле покажет до 25 последних записей.")}</small
    >
    {#if list}
      {#if list.length}
        <div class="results" aria-label={tr("Найденные записи")}>
          {#each list as row (row.id)}
            <button
              aria-pressed={choice?.id === row.id}
              disabled={!!busy}
              onclick={() => (choice = row)}
            >
              <strong>{row.title}{row.alt && row.alt !== row.title ? " · " + row.alt : ""}</strong>
              <small>{candidateSubtitle(row)}</small>
            </button>
          {/each}
        </div>
      {:else}
        <p role="status">
          {onlineResults ? tr("В VNDB ничего не найдено.") : tr("Подходящих сохранённых записей нет.")}
        </p>
      {/if}
    {/if}
    {#if choice}
      <label for="vn-language">{tr("Название в библиотеке")}</label>
      <select id="vn-language" bind:value={language} disabled={!!busy}>
        <option value="keep">{tr("Оставить как есть")}</option>
        <option value="romaji">{tr("Основное название VNDB")}</option>
        <option value="original">{tr("Оригинал")}</option>
        <option value="ru">{tr("Русское, если есть")}</option>
        <option value="en">{tr("Английское, если есть")}</option>
      </select>
      <button class="primary apply" disabled={!!busy} onclick={() => choice && connect(choice)}
        >{tr("Привязать")} {choice.id}</button
      >
    {/if}
  {/if}
  {#if busy}<div class="actions" role="status">
      {busy}{#if !confirmRemoval}<button onclick={cancel}>{tr("Отменить запрос")}</button>{/if}
    </div>{/if}
  {#if error}<div class="alert" role="alert">{error}</div>{/if}
</dialog>

<style>
  .vn {
    margin-top: 16px;
    overflow-wrap: anywhere;
  }
  .top,
  .actions {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }
  .top {
    justify-content: space-between;
  }
  h2,
  h3 {
    margin: 0;
  }
  h4 {
    margin: 14px 0 4px;
  }
  p,
  details,
  .alert,
  .apply {
    margin: 14px 0 0;
  }
  dl {
    display: grid;
    grid-template-columns: minmax(100px, 26%) minmax(0, 1fr);
    gap: 7px 16px;
    margin: 12px 0 0;
    font-size: 13px;
    line-height: 1.5;
    user-select: text;
  }
  dt {
    color: var(--sub);
  }
  .sync-history {
    list-style: none;
    margin: 12px 0;
    padding: 0;
    font-size: 13px;
    user-select: text;
  }
  .sync-history li {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 12px;
    padding: 6px 0;
    border-block-start: 1px solid var(--line);
  }
  .sync-history time {
    font-variant-numeric: tabular-nums;
    color: var(--sub);
  }
  .sync-history span:last-child {
    margin-inline-start: auto;
  }
  .sync-history .failed {
    color: var(--accent);
    font-weight: 600;
  }
  dd {
    margin: 0;
    white-space: pre-line;
  }
  summary {
    cursor: pointer;
    color: var(--accent);
  }
  .accent,
  .results button[aria-pressed="true"] {
    background: var(--soft);
    color: var(--accent);
  }
  dialog {
    width: min(600px, 91vw);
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
    display: block;
    font-weight: 600;
    margin: 16px 0 6px;
  }
  input,
  select,
  .apply {
    width: 100%;
  }
  dialog .actions {
    margin: 12px 0;
  }
  small {
    line-height: 1.55;
  }
  .results {
    display: grid;
    gap: 4px;
    max-height: 30dvh;
    overflow: auto;
    scrollbar-width: thin;
    margin-top: 14px;
  }
  .results button {
    display: grid;
    justify-items: start;
    gap: 2px;
    text-align: left;
    overflow-wrap: anywhere;
    border: 1px solid var(--line);
    height: auto;
    padding: 10px 12px;
  }
  .results button[aria-pressed="true"] {
    border-color: var(--accent);
  }
</style>
