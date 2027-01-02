<script lang="ts">
  import { tr } from "./i18n.svelte";
  import { untrack } from "svelte";
  import { RefreshCw, Search, X, Check, ChevronRight } from "@lucide/svelte";
  import {
    hasSchedule,
    invalid,
    queueLabel,
    summary,
    type Progress,
    type VndbPrefs,
    type VndbStatus,
    type Mode,
  } from "./maintenance";

  let {
    status,
    progress,
    busy,
    run,
    cancel,
    discard,
    save,
    review,
    reviewCount,
  }: {
    status: VndbStatus;
    progress: Progress | null;
    busy: boolean;
    run: (mode: Mode) => Promise<void>;
    cancel: () => Promise<void>;
    discard: () => Promise<void>;
    save: (prefs: VndbPrefs) => Promise<void>;
    review: () => void;
    reviewCount: number;
  } = $props();
  let prefs = $state(untrack(() => ({ ...status.prefs })));
  let confirm = $state<"refresh" | "identify" | null>(null);
  let saving = $state(false);
  let notice = $state("");
  const changed = $derived(
    Object.entries(status.prefs).some(([key, value]) => form[key as keyof VndbPrefs] !== value),
  );
  const form = $derived({
    ...prefs,
    days: prefs.refresh ? prefs.days : status.prefs.days,
    threshold: prefs.link ? prefs.threshold : status.prefs.threshold,
  });
  const problem = $derived(tr(invalid(form)));
  const blocked = $derived(busy || saving || !!status.deferred);
  const titleLanguage = $derived(
    {
      romaji: tr("основное название VNDB"),
      original: tr("название в оригинале"),
      ru: tr("русское название"),
      en: tr("английское название"),
    }[prefs.language],
  );
  async function apply() {
    if (blocked || !changed || problem) return;
    saving = true;
    notice = "";
    try {
      await save({ ...form });
      prefs = { ...form };
      notice = tr("Настройки VNDB сохранены.");
    } catch (e) {
      notice = String(e);
    } finally {
      saving = false;
    }
  }
  function launch(mode: Mode) {
    confirm = null;
    notice = "";
    void run(mode);
  }
</script>

<section class="panel metadata" aria-label={tr("Данные VNDB")}>
  <div class="top">
    <h3>{tr("Данные VNDB")}</h3>
    <span
      >{busy
        ? tr("В работе")
        : status.deferred
          ? tr("В ожидании")
          : hasSchedule(status.prefs)
            ? tr("При запуске")
            : tr("Вручную")}</span
    >
  </div>
  <p>
    {tr("Fluo пропускает скрытые игры и записи с недоступной папкой. Обновление сохраняет ваши названия, добавленные вручную обложки и баннеры, жанры и выбранные издания.")}
  </p>
  {#if busy || status.deferred || progress?.total}
    <div class="progress" role="status">
      <div class="top">
        <strong>{queueLabel(progress, busy, tr) || tr("Очередь VNDB")}</strong>
        {#if busy}<button onclick={cancel}><X />{tr("Остановить очередь")}</button>{/if}
      </div>
      {#if progress?.total}
        <progress value={progress.done} max={progress.total} aria-label={tr("Обработано игр")}></progress>
        <small>{summary(progress, tr)}</small>
        {#if progress.reason}<small>{progress.reason}</small>{/if}
      {/if}
      {#if !busy && status.deferred}
        <p>
          {tr("До закрытия программы можно продолжить с места остановки. Уже обработанные игры останутся без изменений.")}
        </p>
        <div class="actions">
          <button class="primary" onclick={() => launch("retry")}
            >{tr("Повторить отложенные (")}{status.deferred})</button
          >
          <button onclick={discard}>{tr("Очистить очередь")}</button>
        </div>
      {/if}
    </div>
  {/if}
  {#if reviewCount}
    <button class="review" onclick={review}>{tr("Требуют проверки VNDB (")}{reviewCount})<ChevronRight /></button
    >
  {/if}
  {#if confirm && !blocked}
    <div class="ask">
      {#if confirm === "refresh"}
        <strong>{tr("Обновить данные игр (")}{status.refresh})?</strong>
        <p>{tr("Fluo отправит в VNDB номера привязанных записей и загрузит сведения о них.")}</p>
      {:else}
        <strong>{tr("Найти игры в VNDB (")}{status.identify})?</strong>
        <p>
          {tr("Fluo отправит названия папок игр и доступные идентификаторы Steam. Полные пути и заметки останутся на компьютере.")}
        </p>
        <p>
          {prefs.link
            ? (tr("Уверенные совпадения будут привязаны автоматически. Для новых привязок Fluo выберет") + " ") +
              titleLanguage +
              "."
            : tr("Совпадения потребуется подтвердить вручную в карточках игр.")}
        </p>
      {/if}
      <div class="actions">
        <button class="primary" onclick={() => confirm && launch(confirm)}>{tr("Начать обработку")}</button>
        <button onclick={() => (confirm = null)}>{tr("Отмена")}</button>
      </div>
    </div>
  {:else}
    <div class="actions">
      <button
        class="soft"
        disabled={blocked || changed || !status.refresh}
        onclick={() => (confirm = "refresh")}
        ><RefreshCw />{tr("Обновить привязанные (")}{status.refresh})</button
      >
      <button
        class="soft"
        disabled={blocked || changed || !status.identify}
        onclick={() => (confirm = "identify")}><Search />{tr("Определить новые (")}{status.identify})</button
      >
    </div>
    {#if changed}<small>{tr("Сохраните изменения перед запуском очереди.")}</small>{/if}
  {/if}
</section>
<section class="panel metadata" aria-label={tr("Автоматическое обновление VNDB")}>
  <h3>{tr("Автоматическое обновление")}</h3>
  <fieldset
    disabled={blocked}
    onchange={() => {
      notice = "";
      confirm = null;
    }}
  >
    <label class="toggle"
      >{tr("Определять новые игры")}<input type="checkbox" role="switch" bind:checked={prefs.identify} /></label
    >
    <small
      >{tr("При запуске лаунчера и добавлении игр Fluo отправит в VNDB названия папок и номера приложений Steam для ещё не проверенных игр.")}</small
    >
    <label class="toggle"
      >{tr("Обновлять устаревшие данные")}<input
        type="checkbox"
        role="switch"
        bind:checked={prefs.refresh}
      /></label
    >
    <small
      >{tr("Fluo проверит возраст данных при запуске и после пополнения библиотеки. В VNDB отправятся номера привязанных записей.")}</small
    >
    {#if prefs.refresh}
      <label class="field"
        >{tr("Срок актуальности, дней")}
        <input type="number" min="1" max="365" step="1" bind:value={prefs.days} />
      </label>
    {/if}
    <label class="toggle"
      >{tr("Привязывать уверенные совпадения")}<input
        type="checkbox"
        role="switch"
        bind:checked={prefs.link}
      /></label
    >
    <small
      >{tr("Правило действует и при ручном запуске очереди. Неоднозначные результаты появятся в категории «Требуют проверки VNDB».")}</small
    >
    {#if prefs.link}
      <label class="field"
        >{tr("Порог совпадения, %")}
        <input type="number" min="60" max="100" step="1" bind:value={prefs.threshold} />
      </label>
      <label class="field"
        >{tr("Название при первой привязке")}
        <select bind:value={prefs.language}>
          <option value="romaji">{tr("Основное название VNDB")}</option>
          <option value="original">{tr("Оригинал")}</option>
          <option value="ru">{tr("Русское, если есть")}</option>
          <option value="en">{tr("Английское, если есть")}</option>
        </select>
      </label>
    {/if}
    <label class="toggle"
      >{tr("Загружать изображения VNDB")}<input
        type="checkbox"
        role="switch"
        bind:checked={prefs.images}
      /></label
    >
    <small
      >{tr("При привязке и обновлении через интернет Fluo скачает обложку с сервера VNDB. Свои изображения сохранятся. После восстановления архива загрузку нужно разрешить заново.")}</small
    >
    {#if prefs.images}
      <label class="toggle"
        >{tr("Использовать скриншот как баннер")}<input
          type="checkbox"
          role="switch"
          bind:checked={prefs.banner}
        /></label
      >
      <small>{tr("Fluo выберет первый кадр с низкими оценками откровенности и насилия по данным VNDB.")}</small>
    {/if}
    {#if problem}<small class="bad">{problem}</small>{/if}
    <div class="actions">
      <button class="primary" disabled={!changed || !!problem} onclick={apply}
        ><Check />{tr("Сохранить настройки VNDB")}</button
      >
      {#if changed}<button
          onclick={() => {
            prefs = { ...status.prefs };
            notice = "";
          }}>{tr("Отменить изменения")}</button
        >{/if}
      {#if notice}<small role="status">{notice}</small>{/if}
    </div>
  </fieldset>
</section>

<style>
  .metadata {
    min-height: 0;
  }
  .metadata + .metadata {
    margin-top: 16px;
  }
  .top,
  .field,
  .actions {
    display: flex;
    align-items: center;
    gap: 10px;
    justify-content: space-between;
    flex-wrap: wrap;
  }
  .actions {
    justify-content: flex-start;
  }
  h3 {
    margin: 0;
  }
  p {
    margin: 10px 0 16px;
  }
  fieldset {
    margin: 0;
    padding: 0;
    border: 0;
    min-width: 0;
  }
  small {
    display: block;
    line-height: 1.55;
    margin-top: 6px;
  }
  .soft,
  .review {
    color: var(--accent);
    background: var(--soft);
  }
  .review {
    margin-bottom: 14px;
  }
  .toggle {
    margin-top: 16px;
    padding-top: 16px;
  }
  fieldset > .toggle:first-child {
    padding-top: 0;
    border: 0;
  }
  .field,
  fieldset .actions {
    margin-top: 16px;
  }
  .field input {
    width: 96px;
  }
  .field select {
    max-width: 100%;
  }
  .bad {
    color: var(--danger);
  }
  .ask,
  .progress {
    padding: 14px;
    border: 1px solid var(--line);
    border-radius: 10px;
    background: var(--bg);
  }
  .progress {
    margin-bottom: 16px;
  }
  progress {
    display: block;
    width: 100%;
    height: 8px;
    margin: 6px 0;
  }
</style>
