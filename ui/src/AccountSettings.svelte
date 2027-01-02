<script lang="ts">
  import { tr, locale } from "./i18n.svelte";
  import { onMount, onDestroy } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { UserRound, KeyRound, RefreshCw, ShieldCheck, ListChecks, Unplug, X } from "@lucide/svelte";
  import { accountLabel, canReview, validToken, type VnAccount, type Comparison } from "./account";
  import ListReview from "./ListReview.svelte";
  import SyncQueue from "./SyncQueue.svelte";
  import AutoSync from "./AutoSync.svelte";
  import { deliveryText, type Delivered, type Applied, type Choice, type Queued } from "./account";
  let { updated }: { updated: () => Promise<void> } = $props();
  let queue = $state<Queued[]>([]);
  let queueNonce = $state("");
  let askingTime = $state(false);
  function discard(nonce: string) {
    if (nonce) void invoke("discard_vn_review", { nonce }).catch(() => {});
  }
  function hide() {
    if (comparison) discard(comparison.nonce);
    comparison = null;
  }
  async function loadQueue() {
    const nonce = crypto.randomUUID();
    const items = await invoke<Queued[]>("vn_sync_queue", { nonce });
    if (closing) {
      discard(nonce);
      return;
    }
    queueNonce = nonce;
    queue = items;
  }
  async function consent(enabled: boolean) {
    if (working) return;
    askingTime = false;
    working = tr("Сохраняем согласие…");
    error = "";
    notice = "";
    hide();
    try {
      account = await invoke<VnAccount>("set_vn_playtime", { enabled });
      await loadQueue();
      notice = enabled
        ? tr("Игровое время включено. Проверьте заметки при следующей сверке.")
        : tr("Игровое время отключено. Повторите сравнение, чтобы обновить очередь.");
    } catch (e) {
      error = String(e);
    } finally {
      working = "";
    }
  }
  async function apply(choices: Choice[]) {
    if (working || !comparison) return;
    const nonce = comparison.nonce;
    working = tr("Создаём копию базы и применяем решения…");
    error = "";
    notice = "";
    try {
      const result = await invoke<Applied>("apply_vn_review", { nonce, choices });
      comparison = null;
      notice =
        tr("Принято —") + " " +
        result.imported +
        " " + tr("· В очереди —") + " " +
        result.queued +
        " " + tr("· Отложено —") + " " +
        result.held;
      await updated();
      if (!closing) await reload();
    } catch (e) {
      error = String(e);
    } finally {
      working = "";
    }
  }
  function submitQueue() {
    const nonce = queueNonce;
    void request(tr("Проверяем и отправляем изменения…"), async (token) => {
      const result = await invoke<Delivered>("send_vn_queue", { nonce, token });
      notice = deliveryText(result, tr);
      error = result.reason || "";
      if (!closing) await reload();
    });
  }
  let account = $state<VnAccount | null>(null);
  let comparison = $state<Comparison | null>(null);
  let replacing = $state(false);
  let forget = $state<boolean | null>(null);
  let input = $state("");
  let working = $state("");
  let error = $state("");
  let notice = $state("");
  let job = $state("");
  let closing = false;
  let accepting = $derived(!!account && (!account.stored || replacing));
  async function reload() {
    account = await invoke<VnAccount>("vn_account_status");
    if (!closing) await loadQueue();
  }
  onMount(() => {
    void reload().catch((e) => {
      error = String(e);
    });
  });
  onDestroy(() => {
    closing = true;
    discard(queueNonce);
    input = "";
    hide();
    if (job) void invoke("cancel_vn", { token: job }).catch(() => {});
  });
  async function request(label: string, run: (token: string) => Promise<void>) {
    if (working) return;
    const token = crypto.randomUUID();
    working = label;
    notice = "";
    job = token;
    hide();
    error = "";
    try {
      await run(token);
    } catch (e) {
      if (!closing) {
        error = String(e);
        try {
          await reload();
        } catch {
          account = null;
        }
      }
    } finally {
      working = "";
      job = "";
    }
  }
  function verify(fresh: boolean) {
    if (fresh && !validToken(input)) return;
    void request(tr("Проверяем токен…"), async (token) => {
      const secret = fresh ? input.trim() : null;
      input = "";
      account = await invoke<VnAccount>("verify_vn_account", { token, secret });
      await loadQueue();
      replacing = false;
      notice = tr("Токен проверен. Доступ к списку подтверждён.");
    });
  }
  function compare() {
    void request(tr("Сравниваем библиотеку со списком VNDB…"), async (token) => {
      const result = await invoke<Comparison>("compare_vn_list", { token });
      if (closing) {
        discard(result.nonce);
        return;
      }
      await reload();
      if (!closing && account?.id === result.user) comparison = result;
      else discard(result.nonce);
    });
  }
  async function cancel() {
    if (!job) return;
    try {
      await invoke("cancel_vn", { token: job });
    } catch (e) {
      error = String(e);
    }
  }
  async function disconnect() {
    if (forget === null || working) return;
    working = tr("Сохраняем изменения…");
    error = "";
    notice = "";
    input = "";
    hide();
    try {
      account = await invoke<VnAccount>("disconnect_vn_account", { forget });
      await loadQueue();
      notice = forget
        ? tr("Привязка удалена. Игры и записи в VNDB сохранены.")
        : tr("Токен удалён с этого компьютера.");
      forget = null;
      replacing = false;
    } catch (e) {
      error = String(e);
    } finally {
      working = "";
    }
  }
</script>

<section class="panel account" aria-label={tr("Подключение аккаунта VNDB")}>
  <header>
    <h3><UserRound />{tr("Аккаунт VNDB")}</h3>
    {#if account}<strong class={{ connected: canReview(account) }}>{tr(accountLabel(account))}</strong>{/if}
  </header>
  {#if account}
    {#if account.id}
      <div class="identity">
        <b>{account.username || tr("Пользователь VNDB")} · {account.id}</b>
        {#if !account.stored}<p>
            {tr("Для этого профиля нет сохранённого токена. Введите его заново, чтобы подключить аккаунт.")}
          </p>
        {:else if !canReview(account)}<p>
            {tr("Проверьте токен или замените его. Понадобятся права на чтение и изменение списка.")}
          </p>
        {:else}
          <small
            >{tr("Чтение и изменение списка")}{#if account.checked}
              {tr("· Проверено")} {new Date(account.checked).toLocaleString(locale.language)}{/if}</small
          >
        {/if}
      </div>
    {/if}
    {#if forget !== null}
      <div class="ask">
        <b>{forget ? tr("Удалить привязку аккаунта?") : tr("Отключить аккаунт на этом компьютере?")}</b>
        <p>
          {forget
            ? tr("Fluo удалит токен, имя, идентификатор и очередь синхронизации, включая нерешённые конфликты.")
            : tr("Fluo удалит токен. Имя пользователя и очередь синхронизации сохранятся.")} {tr("Игры, отзывы и список в VNDB останутся без изменений.")}
        </p>
        <div class="actions">
          <button onclick={() => (forget = null)} disabled={!!working}>{tr("Отмена")}</button>
          <button class="primary" onclick={disconnect} disabled={!!working}
            >{forget ? tr("Удалить привязку") : tr("Удалить токен")}</button
          >
        </div>
      </div>
    {:else}
      {#if accepting}
        <form
          onsubmit={(event) => {
            event.preventDefault();
            verify(true);
          }}
        >
          <p>
            {tr("Создайте личный токен в настройках VNDB. Выберите права")} <b>listread</b> {tr("и")} <b>listwrite</b>{tr(". Пароль от аккаунта не нужен.")}
          </p>
          <label for="vn-key">{tr("Личный токен VNDB")}</label>
          <div class="actions">
            <input
              id="vn-key"
              type="password"
              placeholder={tr("Вставьте токен")}
              autocomplete="off"
              spellcheck="false"
              disabled={!!working}
              bind:value={input}
            />
            <button type="submit" class="primary" disabled={!!working || !validToken(input)}
              ><KeyRound />{tr("Проверить и подключить")}</button
            >
            {#if replacing}<button
                type="button"
                disabled={!!working}
                onclick={() => {
                  replacing = false;
                  input = "";
                }}>{tr("Отмена")}</button
              >{/if}
          </div>
          {#if input && !validToken(input)}<small
              >{tr("Проверьте длину токена и уберите пробелы внутри строки.")}</small
            >{/if}
          <small class="protection"
            ><ShieldCheck />{tr("Токен передаётся только VNDB и хранится в зашифрованном виде для текущего пользователя Windows. В резервную копию он не попадает.")}</small
          >
        </form>
      {/if}
      {#if account.id && !replacing}
        <div class="actions">
          {#if account.stored}
            <button disabled={!!working} onclick={() => verify(false)}
              ><RefreshCw />{tr("Проверить токен")}</button
            >
            <button
              disabled={!!working}
              onclick={() => {
                replacing = true;
                hide();
              }}><KeyRound />{tr("Заменить токен")}</button
            >
            <button disabled={!!working} onclick={() => (forget = false)}><Unplug />{tr("Отключить")}</button>
          {/if}
          <button
            disabled={!!working}
            onclick={() => {
              forget = true;
              input = "";
            }}>{tr("Забыть аккаунт")}</button
          >
        </div>
      {/if}
    {/if}
  {/if}
  {#if working}<div class="actions" role="status">
      {working}{#if job}<button onclick={cancel}><X />{tr("Отменить запрос")}</button>{/if}
    </div>{/if}
  {#if notice}<small role="status">{notice}</small>{/if}
  {#if error}<div class="alert" role="alert">{error}</div>{/if}
</section>
{#if account && forget === null && !replacing}
  <section class="panel account" aria-label={tr("Сравнение с VNDB")}>
    <header><h3><ListChecks />{tr("Личный список")}</h3></header>
    <p>
      {tr("Fluo получит список VNDB и сравнит статусы, оценки и заметки VNDB. Личные заметки и отзывы останутся на компьютере.")}
    </p>
    {#if canReview(account)}
      <label class="toggle"
        >{tr("Добавлять игровое время в заметку VNDB")}
        <input
          type="checkbox"
          role="switch"
          checked={account.playtime}
          disabled={!!working || askingTime}
          onchange={(event) => {
            event.currentTarget.checked = account?.playtime ?? false;
            if (account?.playtime) void consent(false);
            else askingTime = true;
          }}
        />
      </label>
      {#if askingTime}
        <div class="ask">
          <p>
            {tr("Fluo добавит длительность игры в конец заметки. При отправке её смогут увидеть пользователи VNDB, которым доступен ваш список. Если включена автоотправка заметок VNDB, время уйдёт без дополнительного подтверждения.")}
          </p>
          <div class="actions">
            <button class="primary" disabled={!!working} onclick={() => consent(true)}
              >{tr("Разрешить добавление времени")}</button
            >
            <button onclick={() => (askingTime = false)}>{tr("Отмена")}</button>
          </div>
        </div>
      {:else}
        <small
          >{tr("Разрешение действует только на этом компьютере. Отключение не меняет уже отправленные заметки.")}</small
        >
      {/if}
    {/if}
    <div class="actions">
      <button onclick={compare} disabled={!!working || askingTime || !canReview(account)}
        >{tr("Сравнить с VNDB")}</button
      >
      {#if comparison}<button disabled={!!working} onclick={hide}>{tr("Скрыть результаты")}</button>{/if}
    </div>
    <small>{tr("Сравнение не меняет игры и записи на сайте.")}</small>
    {#if comparison}{#key comparison}<ListReview
          plan={comparison}
          {apply}
          disabled={!!working || askingTime}
        />{/key}{/if}
  </section>
  {#if account.id}
    {#key queueNonce}
      <AutoSync {account} disabled={!!working || askingTime || !!comparison} />
    {/key}
  {/if}
  {#if queue.length}
    {#key queueNonce}<SyncQueue
        {queue}
        {account}
        send={submitQueue}
        disabled={!!working || askingTime || !!comparison}
      />{/key}
  {/if}
{/if}

<style>
  .account + .account {
    margin-top: 16px;
  }
  header,
  .actions,
  .protection {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
  }
  header {
    justify-content: space-between;
    margin-bottom: 16px;
    white-space: normal;
    padding: 0;
  }
  form {
    display: block;
  }
  form button {
    padding: 9px 14px;
  }
  form input {
    margin: 0;
  }
  .account header h3 {
    display: flex;
    align-items: center;
    gap: 9px;
    margin: 0;
  }
  strong,
  small {
    color: var(--muted);
  }
  small {
    display: block;
    line-height: 1.55;
    margin-top: 12px;
  }
  .connected {
    color: var(--accent);
  }
  .identity {
    padding: 0 0 15px;
    overflow-wrap: anywhere;
  }
  p {
    margin: 0 0 14px;
    max-width: 76ch;
  }
  .identity p,
  .ask p {
    margin: 8px 0 0;
  }
  .ask,
  .identity + form {
    border-top: 1px solid var(--line);
    padding-top: 16px;
  }
  .actions {
    margin-top: 10px;
  }
  .protection {
    flex-wrap: nowrap;
    align-items: flex-start;
    max-width: 84ch;
  }
  .protection :global(svg) {
    flex: none;
    margin-top: 2px;
    color: var(--accent);
  }
  input {
    flex: 1;
    min-width: min(100%, 260px);
  }
  label {
    font-weight: 600;
  }
  .alert {
    margin-top: 12px;
  }
</style>
