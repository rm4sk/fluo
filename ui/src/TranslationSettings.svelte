<script lang="ts">
  import { tr, locale } from "./i18n.svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { onMount } from "svelte";
  import { Languages, Trash2, X, Check } from "@lucide/svelte";
  import {
    createTranslationTask,
    invalidServer,
    languages,
    services,
    type TranslationPrefs,
    type TranslationState,
  } from "./translation";
  let saved = $state<TranslationState>();
  let draft = $state<TranslationPrefs>();
  let error = $state("");
  let notice = $state("");
  let testing = $state(false);
  let saving = $state(false);
  let confirming = $state(false);
  const task = createTranslationTask(invoke);
  const dirty = $derived(
    !!draft &&
      !!saved &&
      (draft.auto !== saved.prefs.auto ||
        draft.service !== saved.prefs.service ||
        draft.target !== saved.prefs.target ||
        draft.instance.trim() !== saved.prefs.instance),
  );
  const invalid = $derived(draft?.service === "lingva" && invalidServer(draft.instance));

  function accept(value: TranslationState) {
    saved = value;
    draft = { ...value.prefs };
  }
  onMount(() => {
    void invoke<TranslationState>("translation_state")
      .then(accept)
      .catch((e) => {
        error = String(e);
      });
    return () => task.cancel();
  });
  function reset() {
    confirming = false;
    notice = "";
    error = "";
  }
  function stop() {
    task.cancel();
    testing = false;
  }
  async function apply(enabled: boolean) {
    if (!draft || !saved || saving || (enabled && invalid)) return;
    stop();
    reset();
    saving = true;
    const prefs = enabled
      ? { ...draft, enabled: true, instance: draft.instance.trim() }
      : { ...saved.prefs, enabled: false };
    try {
      accept(await invoke<TranslationState>("set_translation", { prefs }));
      notice = enabled
        ? tr("Настройки перевода сохранены.")
        : tr("Перевод отключён. Сохранённые переводы остались в библиотеке.");
    } catch (e) {
      error = String(e);
    } finally {
      saving = false;
    }
  }
  async function test() {
    if (!saved?.prefs.enabled || dirty || testing || saving) return;
    reset();
    testing = true;
    try {
      const answer = await task.run(null, false);
      if (!answer) return;
      notice = answer.text;
      testing = false;
    } catch (e) {
      error = String(e);
      testing = false;
    }
  }
  async function clearCache() {
    if (!saved || !confirming || saving) return;
    reset();
    saving = true;
    try {
      await invoke("clear_translation_cache");
      saved.count = 0;
      notice = tr("Кэш переводов очищен.");
    } catch (e) {
      error = String(e);
    } finally {
      saving = false;
    }
  }
</script>

<section class="panel translator" aria-label={tr("Перевод описаний")}>
  <div class="top">
    <h3>{tr("Перевод описаний")}</h3>
    {#if saved}
      <span class={{ enabled: saved.prefs.enabled }}
        >{saved.prefs.enabled ? (saved.prefs.auto ? tr("Автоматически") : tr("По кнопке")) : tr("Выключен")}</span
      >
    {/if}
  </div>
  {#if draft && saved}
    <p>
      {tr("Fluo отправляет выбранному сервису текст описания из VNDB. Заметки, отзывы и пути к играм остаются на компьютере.")}
    </p>
    <fieldset disabled={saving || testing} onchange={reset}>
      <div class="columns">
        <label
          >{tr("Сервис перевода")}
          <select bind:value={draft.service}>
            {#each Object.entries(services) as [id, name] (id)}<option value={id}>{name}</option>{/each}
          </select>
        </label>
        <label
          >{tr("Язык перевода")}
          <select bind:value={draft.target}>
            {#each Object.entries(languages) as [id, name] (id)}<option value={id}>{name}</option>{/each}
          </select>
        </label>
      </div>
      {#if draft.service === "lingva"}
        <label
          >{tr("Сервер Lingva")}
          <input
            type="url"
            aria-invalid={invalid}
            maxlength="2048"
            bind:value={draft.instance}
            spellcheck={false}
            oninput={reset}
          />
        </label>
        {#if invalid}<small class="bad">{tr("Укажите адрес с HTTPS без логина, пароля и параметров.")}</small>
        {:else}<small
            >{tr("Сервер получает текст описания в адресе запроса. Выберите сервер, которому доверяете.")}</small
          >{/if}
      {:else if draft.service === "mymemory"}
        <small>{tr("MyMemory переводит с английского. У сервиса есть суточный лимит.")}</small>
      {:else}
        <small>{tr("Google Translate определяет язык описания автоматически.")}</small>
      {/if}
      <label class="toggle"
        >{tr("Переводить при открытии карточки")}
        <input type="checkbox" role="switch" bind:checked={draft.auto} />
      </label>
      <small
        >{draft.auto
          ? tr("При открытии карточки Fluo сначала проверит кэш. Если перевода нет, отправит описание на перевод.")
          : tr("В карточке игры с описанием появится кнопка «Перевести описание».")}</small
      >
    </fieldset>
    <div class="actions">
      {#if !saved.prefs.enabled || dirty}
        <button class="primary" disabled={saving || testing || invalid} onclick={() => apply(true)}>
          {#if saved.prefs.enabled}<Check />{tr("Сохранить изменения")}{:else}<Languages />{tr("Включить перевод")}{/if}
        </button>
      {/if}
      {#if saved.prefs.enabled}
        {#if testing}
          <button onclick={stop}><X />{tr("Отменить проверку")}</button>
          <small role="status">{tr("Проверяем сервис…")}</small>
        {:else if !dirty}
          <button class="soft" disabled={saving} onclick={test}>{tr("Проверить сервис")}</button>
        {/if}
        <button disabled={saving} onclick={() => apply(false)}>{tr("Отключить перевод")}</button>
      {/if}
    </div>
    {#if saved.prefs.enabled && !dirty && !testing}
      <small>{tr("Для проверки Fluo отправит фразу «A summer journey begins on a small island.»")}</small>
    {/if}
    <div class="cache">
      <div>
        <strong>{tr("Кэш переводов")}</strong>
        <small
          >{saved.count
            ? (tr("Сохранено переводов —") + " ") + saved.count.toLocaleString(locale.language)
            : tr("Кэш пуст")}</small
        >
      </div>
      {#if confirming}
        <div class="confirm">
          <small>{tr("Удалить все сохранённые переводы? Для повторного перевода понадобится интернет.")}</small>
          <div class="actions">
            <button onclick={() => (confirming = false)}>{tr("Отмена")}</button>
            <button class="bad" onclick={clearCache}>{tr("Удалить переводы")}</button>
          </div>
        </div>
      {:else}
        <button
          disabled={!saved.count || testing || saving}
          onclick={() => {
            reset();
            confirming = true;
          }}><Trash2 />{tr("Очистить кэш")}</button
        >
      {/if}
    </div>
  {:else if !error}
    <p role="status">{tr("Загружаем настройки…")}</p>
  {/if}
  {#if notice}<div class="notice" role="status">{notice}</div>{/if}
  {#if error}<div class="alert" role="alert">{error}</div>{/if}
</section>

<style>
  .translator {
    min-height: 0;
  }
  .top,
  .actions,
  .cache {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }
  .top,
  .cache {
    justify-content: space-between;
  }
  h3 {
    margin: 0;
  }
  .enabled {
    color: var(--accent);
  }
  p {
    margin: 10px 0 18px;
  }
  fieldset {
    margin: 0;
    padding: 0;
    border: 0;
    min-width: 0;
  }
  .columns {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(230px, 100%), 1fr));
    gap: 14px;
  }
  label:not(.toggle) {
    display: grid;
    gap: 6px;
    min-width: 0;
    font-weight: 600;
  }
  .columns + label {
    margin-top: 14px;
  }
  select,
  input {
    font-weight: 400;
    width: 100%;
  }
  small {
    display: block;
    line-height: 1.55;
    margin-top: 6px;
  }
  .actions {
    margin-top: 16px;
  }
  .cache {
    border-top: 1px solid var(--line);
    margin-top: 20px;
    padding-top: 16px;
  }
  .confirm {
    max-width: 390px;
  }
  .confirm .actions {
    justify-content: flex-end;
    margin-top: 6px;
  }
  .bad {
    color: var(--danger);
  }
  .soft,
  .notice {
    background: var(--soft);
    color: var(--accent);
  }
  .notice,
  .alert {
    margin-top: 16px;
  }
  .notice {
    border-radius: 8px;
    padding: 10px 12px;
    overflow-wrap: anywhere;
  }
</style>
