<script lang="ts">
  import { tr } from "./i18n.svelte";
  import type { Draft, DraftKey } from "./catalog";

  let { mine, saved, fields, statuses, resolve }: {
    mine: Draft;
    saved: Draft;
    fields: DraftKey[];
    statuses: string[];
    resolve: (key: DraftKey, useSaved: boolean) => void;
  } = $props();

  const labels: Record<DraftKey, string> = $derived({
    title: tr("Название"), translator: tr("Переводчик"), genres: tr("Свои жанры"),
    status: tr("Статус"), notes: tr("Заметки"), review: tr("Мой отзыв"),
    rating: tr("Оценка"), hidden: tr("Скрыта"), favorite: tr("В избранном"),
  });
  function display(draft: Draft, key: DraftKey) {
    const value = draft[key];
    if (key === "status") return statuses[draft.status] ?? tr("Неизвестный статус");
    if (typeof value === "boolean") return value ? tr("Да") : tr("Нет");
    if (value == null || value === "") return tr("Пусто");
    return String(value);
  }
</script>

<section aria-label={tr("Изменения карточки")}>
  <strong>{tr("Карточка обновилась, пока вы её редактировали")}</strong>
  <div>{tr("Выберите, какие значения оставить. Остальные правки сохранятся вместе с карточкой.")}</div>
  {#each fields as key (key)}
    <div class="field" role="group" aria-label={labels[key]}>
      <strong>{labels[key]}</strong>
      <div class="choices">
        <div>
          <small>{tr("Ваш черновик")}</small>
          <p>{display(mine, key)}</p>
          <button onclick={() => resolve(key, false)}>{tr("Оставить моё")}</button>
        </div>
        <div>
          <small>{tr("Сейчас в библиотеке")}</small>
          <p>{display(saved, key)}</p>
          <button onclick={() => resolve(key, true)}>{tr("Принять из библиотеки")}</button>
        </div>
      </div>
    </div>
  {/each}
</section>

<style>
  section {
    background: var(--soft);
    border-radius: 12px;
    margin: 14px 0;
    padding: 16px;
    display: grid;
    gap: 8px;
  }
  .field { border-top: 1px solid var(--line); padding-top: 12px; }
  .choices {
    margin-top: 8px;
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 210px), 1fr));
    gap: 12px;
  }
  .choices > div {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    padding: 12px;
    background: var(--panel);
    border-radius: 9px;
    min-width: 0;
  }
  p {
    margin: 6px 0 12px;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    max-height: 10em;
    overflow: auto;
    width: 100%;
  }
  button { margin-top: auto; color: var(--accent); }
</style>
