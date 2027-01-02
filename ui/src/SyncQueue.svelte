<script lang="ts">
  import { tr, locale } from "./i18n.svelte";
  import { canReview, fields, pendingRows, showValue, type VnAccount, type Queued } from "./account";
  let {
    queue,
    account,
    send,
    disabled,
  }: { queue: Queued[]; account: VnAccount; send: () => void; disabled: boolean } = $props();
  let pending = $derived(pendingRows(queue));
  let confirming = $state(false);
  let limit = $state(25);
  let ready = $derived(canReview(account) && account.initial && pending.length > 0);
  let rows = $derived(confirming ? pending : queue);
</script>

<section class="panel queue" aria-label={tr("Очередь синхронизации")}>
  <h3>{tr("Очередь синхронизации")}</h3>
  <p>{tr("На отправку —")} {pending.length} {tr("· Требуют решения —")} {queue.length - pending.length}</p>
  {#if !canReview(account)}
    <small>{tr("Подключите этот аккаунт для проверки очереди.")}</small>
  {:else if !account.initial || queue.length > pending.length}
    <small>{tr("Сравните список ещё раз, чтобы разрешить конфликты и проверить отложенные поля.")}</small>
  {/if}
  {#if confirming}
    <p>
      {tr("Проверьте все значения ниже. Fluo сверит каждую запись и отправит выбранные поля в аккаунт")} <b
        >{account.username} · {account.id}</b
      >{tr(". Изменившиеся поля останутся в очереди до повторной проверки.")}
    </p>
    {#if account.playtime && pending.some((r) => r.field === "notes")}<p>
        {tr("В заметку VNDB может попасть время игры.")}
      </p>{/if}
  {/if}
  {#each rows.slice(0, limit) as row (row.game + ":" + row.field)}
    <article>
      <div class="top">
        <b>{row.title} · {row.vn} · {tr(fields[row.field])}</b>
        <small
          >{row.conflict
            ? tr("Требует решения")
            : !row.known
              ? tr("Нужна сверка")
              : row.error
                ? tr("Ошибка отправки")
                : tr("В очереди")}</small
        >
      </div>
      <div class="pair">
        <div>
          <small>{tr("В VNDB при сверке")}</small>
          <p>{showValue(row.field, row.remote, tr, locale.language)}</p>
        </div>
        <div>
          <small>{tr("В библиотеке при сверке")}</small>
          <p>{showValue(row.field, row.local, tr, locale.language)}</p>
        </div>
      </div>
      {#if row.error}<small>{row.error} {tr("· Попыток —")} {row.attempts}</small>{/if}
    </article>
  {/each}
  <div class="actions">
    {#if rows.length > limit}<button onclick={() => (limit += 25)}>{tr("Показать ещё")}</button>{/if}
    {#if confirming}
      <button
        class="primary"
        disabled={disabled || !ready || rows.length > limit}
        onclick={() => {
          confirming = false;
          send();
        }}>{tr("Отправить в VNDB (")}{pending.length})</button
      >
      <button {disabled} onclick={() => (confirming = false)}>{tr("Отмена")}</button>
    {:else if pending.length}
      <button class="primary" disabled={disabled || !ready} onclick={() => (confirming = true)}
        >{pending.some((r) => r.error)
          ? tr("Проверить перед повтором")
          : tr("Проверить перед отправкой")}</button
      >
    {/if}
  </div>
</section>

<style>
  .queue {
    margin-top: 16px;
    overflow-wrap: anywhere;
  }
  p {
    margin: 8px 0;
  }
  article {
    border-top: 1px solid var(--line);
    margin-top: 14px;
    padding-top: 14px;
  }
  .actions,
  .top,
  .pair {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
  }
  .top {
    justify-content: space-between;
  }
  .pair {
    margin-top: 8px;
    align-items: flex-start;
  }
  .pair > div {
    flex: 1;
    min-width: min(100%, 190px);
  }
  .pair p {
    white-space: pre-wrap;
    max-height: 12rem;
    overflow: auto;
    margin: 3px 0;
  }
  .actions {
    margin-top: 14px;
  }
</style>
