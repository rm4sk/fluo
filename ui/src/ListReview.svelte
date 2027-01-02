<script lang="ts">
  import { tr, locale } from "./i18n.svelte";
  import { fields, filterRows, showValue, type SyncField, type Comparison } from "./account";
  import { countChoices, decisionId, reviewChoices, type Choice } from "./account";
  let {
    plan,
    apply,
    disabled,
  }: { plan: Comparison; apply: (choices: Choice[]) => Promise<void>; disabled: boolean } = $props();
  let selected = $state<Record<string, Choice>>({});
  let confirming = $state(false);
  let choices = $derived(reviewChoices(plan.items, selected));
  let counts = $derived(countChoices(choices));
  let query = $state("");
  let field = $state<SyncField | "all">("all");
  let limit = $state(30);
  let rows = $derived(filterRows(plan.items, query, field));
</script>

<div class="review">
  <p>
    {tr("В VNDB —")} {plan.total} {tr("· Сопоставлено игр —")} {plan.matched} {tr("· Совпадает полей —")} {plan.equal} {tr("· Только в VNDB —")} {plan.remote_only}
  </p>
  {#if plan.suggestions.length}
    <details>
      <summary>{tr("Возможные привязки (")}{plan.suggestions.length})</summary>
      <p>{tr("Для привязки укажите номер записи в поиске VNDB на странице игры.")}</p>
      {#each plan.suggestions as row (row.game)}
        <div>{row.title} → {row.name} · {row.vn}</div>
      {/each}
    </details>
  {/if}
  {#if plan.items.length}
    <div class="tools">
      <input
        type="search"
        bind:value={query}
        oninput={() => (limit = 30)}
        aria-label={tr("Поиск различий")}
        placeholder={tr("Название или номер VNDB")}
      />
      <select aria-label={tr("Поле сравнения")} bind:value={field} onchange={() => (limit = 30)}>
        <option value="all">{tr("Все поля")}</option>
        {#each Object.entries(fields) as [id, name] (id)}<option value={id}>{tr(name)}</option>{/each}
      </select>
    </div>
    <small role="status">{tr("Различий —")} {rows.length}</small>
    {#each rows.slice(0, limit) as row (row.game + ":" + row.field)}
      <article>
        <b>{row.title} · {row.vn}</b> <span>{tr(fields[row.field])}</span>
        <div class="values">
          <div>
            <small>{tr("В библиотеке")}</small>
            <p>{showValue(row.field, row.local, tr, locale.language)}</p>
          </div>
          <div>
            <small>{tr("В VNDB")}</small>
            <p>{showValue(row.field, row.remote, tr, locale.language)}</p>
          </div>
        </div>
        <label
          >{tr("Действие")}
          <select
            aria-label={row.title + " · " + tr(fields[row.field])}
            disabled={disabled || confirming}
            value={selected[decisionId(row)] ?? "later"}
            onchange={(e) => (selected[decisionId(row)] = e.currentTarget.value as Choice)}
          >
            <option value="later">{tr("Решить позже")}</option>
            <option value="server">{tr("Принять в библиотеку")}</option>
            <option value="local">{tr("Поставить в очередь на отправку")}</option>
          </select>
        </label>
      </article>
    {/each}
    {#if rows.length > limit}<button onclick={() => (limit += 30)}>{tr("Показать ещё")}</button>{/if}
  {:else}
    <p>{tr("Различий в полях привязанных игр нет.")}</p>
  {/if}
  {#if plan.matched}
    <div class="summary">
      <strong>{tr("Принять —")} {counts.server} {tr("· В очередь —")} {counts.local} {tr("· Отложить —")} {counts.later}</strong>
      {#if confirming}
        <p>
          {tr("Fluo создаст копию базы в папке Backups и применит решения для всех полей, включая скрытые фильтром. Очередь будет составлена заново. Отложенные поля останутся без отправки.")}
        </p>
        <div class="tools">
          <button class="primary" {disabled} onclick={() => apply(choices)}>{tr("Сохранить решения")}</button>
          <button {disabled} onclick={() => (confirming = false)}>{tr("Отмена")}</button>
        </div>
      {:else}
        <div class="tools">
          <button class="primary" {disabled} onclick={() => (confirming = true)}
            >{tr("Проверить решения")}</button
          >
        </div>
      {/if}
    </div>
  {/if}
</div>

<style>
  .summary {
    border-top: 1px solid var(--line);
    margin-top: 16px;
    padding-top: 16px;
  }
  .summary p {
    margin: 8px 0;
  }
  label {
    display: flex;
    align-items: center;
    gap: 12px;
    flex-wrap: wrap;
  }
  select {
    max-width: 100%;
  }
  .review,
  article {
    margin-top: 16px;
    border-top: 1px solid var(--line);
    padding-top: 14px;
    overflow-wrap: anywhere;
  }
  small,
  span {
    color: var(--muted);
  }
  span {
    margin-left: 8px;
    display: inline;
  }
  .tools,
  .values {
    display: flex;
    gap: 12px;
    flex-wrap: wrap;
    margin: 12px 0;
  }
  .values > div,
  input {
    flex: 1;
    min-width: min(100%, 200px);
  }
  .values p {
    white-space: pre-wrap;
    margin: 4px 0;
    max-height: 14rem;
    overflow: auto;
  }
  summary {
    cursor: pointer;
    color: var(--accent);
  }
  details p {
    margin: 10px 0;
  }
</style>
