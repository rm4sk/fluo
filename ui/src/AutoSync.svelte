<script lang="ts">
  import { tr, locale } from "./i18n.svelte";
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { RefreshCw } from "@lucide/svelte";
  import { autoError, autoFields, needsApproval, type AutoStatus, type AutoPrefs } from "./autoSync";
  import { canReview, type VnAccount } from "./account";

  let { account, disabled }: { account: VnAccount; disabled: boolean } = $props();
  let current = $state<AutoStatus | null>(null);
  let draft = $state<AutoPrefs | null>(null);
  let confirming = $state(false);
  let saving = $state(false);
  let error = $state("");
  let notice = $state("");
  let available = $derived(canReview(account) && account.initial);
  let changed = $derived(!!current && JSON.stringify(current.prefs) !== JSON.stringify(draft));
  let problem = $derived(draft ? tr(autoError(draft)) : "");

  function load(value: AutoStatus) {
    current = value;
    draft = { ...value.prefs };
    confirming = false;
    error = "";
  }
  onMount(() => {
    void invoke<AutoStatus>("vn_automatic")
      .then(load)
      .catch((e) => (error = String(e)));
  });
  async function save() {
    if (!current || !draft || !available || problem || saving || disabled) return;
    if (!confirming && needsApproval(current.prefs, draft)) {
      confirming = true;
      return;
    }
    saving = true;
    notice = "";
    error = "";
    try {
      const result = await invoke<AutoStatus>("set_vn_automatic", {
        user: account.id,
        prefs: $state.snapshot(draft),
      });
      load(result);
      notice = result.prefs.enabled
        ? tr("Настройки автосинхронизации сохранены.")
        : tr("Автосинхронизация отключена. Очередь сохранена.");
    } catch (e) {
      error = String(e);
    } finally {
      saving = false;
      confirming = false;
    }
  }
</script>

<section class="panel automatic" aria-label={tr("Автосинхронизация VNDB")}>
  <header>
    <h3><RefreshCw />{tr("Автосинхронизация")}</h3>
    <small>{current?.prefs.enabled && available ? tr("Включена") : tr("Выключена")}</small>
  </header>
  {#if !available}
    <p>
      {!canReview(account)
        ? tr("Для автосинхронизации подключите аккаунт на этом компьютере.")
        : tr("Сначала сравните список с VNDB и примените решения.")}
    </p>
  {:else if current && draft}
    <p>
      {tr("Fluo может отправлять изменения в VNDB автоматически. Если значение изменилось на сайте, вы решите, какую версию оставить.")}
    </p>
    <fieldset
      disabled={disabled || saving || confirming}
      onchange={() => {
        notice = "";
        error = "";
      }}
    >
      <label class="toggle"
        >{tr("Синхронизировать автоматически")}
        <input
          type="checkbox"
          role="switch"
          checked={draft.enabled}
          onchange={(e) => {
            if (draft) draft.enabled = e.currentTarget.checked;
            if (current?.prefs.enabled && !e.currentTarget.checked) {
              draft = { ...current.prefs, enabled: false };
              void save();
            }
          }}
        />
      </label>
      {#if draft.enabled}
        <div class="fields">
          <label><input type="checkbox" bind:checked={draft.status} /> {tr("Статусы")}</label>
          <label><input type="checkbox" bind:checked={draft.vote} /> {tr("Оценки")}</label>
          <label><input type="checkbox" bind:checked={draft.notes} /> {tr("Заметки VNDB")}</label>
        </div>
        <small
          >{tr("Личные заметки и отзывы останутся на компьютере.")}{#if draft.notes && account.playtime}
            {tr("В заметки VNDB будет добавлено игровое время.")}{/if}</small
        >
        <label class="toggle"
          >{tr("Проверять список при запуске")}<input
            type="checkbox"
            role="switch"
            bind:checked={draft.startup}
          /></label
        >
        <label class="toggle"
          >{tr("Отправлять очередь при выходе")}<input
            type="checkbox"
            role="switch"
            bind:checked={draft.exit}
          /></label
        >
        <label class="interval"
          >{tr("Интервал проверки, мин")}<input
            type="number"
            min="0"
            max="1440"
            step="1"
            bind:value={draft.minutes}
          /></label
        >
        <small
          >{tr("Укажите от 1 до 1440 минут. При 0 Fluo отправляет ваши изменения без периодической сверки.")}</small
        >
      {/if}
    </fieldset>
    {#if problem}<p class="alert" role="alert">{problem}</p>{/if}
    {#if confirming}
      <div class="ask">
        <b>{tr("Разрешить отправку в")} {account.username} · {account.id}?</b>
        <p>
          {tr("Fluo будет отправлять")} {autoFields(draft, account.playtime, tr)}{tr(", в том числе из очереди, без дополнительного подтверждения. Изменения будут видны тем, кому доступен ваш список VNDB.")}
        </p>
        <div class="actions">
          <button class="primary" onclick={save} disabled={disabled || saving}
            >{tr("Разрешить автоотправку")}</button
          >
          <button onclick={() => (confirming = false)} disabled={saving}>{tr("Отмена")}</button>
        </div>
      </div>
    {:else if changed}
      <div class="actions">
        <button class="primary" onclick={save} disabled={disabled || saving || !!problem}
          >{tr("Сохранить автосинхронизацию")}</button
        >
        <button disabled={saving} onclick={() => current && load(current)}>{tr("Отменить изменения")}</button>
      </div>
    {/if}
    {#if current.prefs.enabled}
      {#if current.lastCheck}<small
          >{tr("Последняя сверка —")} {new Date(current.lastCheck).toLocaleString(locale.language)}</small
        >{/if}
      {#if current.message}<small>{current.message}</small>{/if}
    {/if}
    {#if notice}<small role="status">{notice}</small>{/if}
  {/if}
  {#if error}<p class="alert" role="alert">{error}</p>{/if}
</section>

<style>
  .automatic {
    margin-top: 16px;
  }
  header,
  h3,
  .fields,
  .fields label,
  .interval,
  .actions {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
  }
  header,
  .interval {
    justify-content: space-between;
  }
  header {
    padding: 0;
    white-space: normal;
    height: auto;
  }
  h3 {
    margin: 0;
  }
  h3 :global(svg) {
    color: var(--accent);
    width: 19px;
    height: 19px;
  }
  fieldset {
    margin: 0;
    min-width: 0;
    padding: 0;
    border: 0;
  }
  .fields {
    gap: 12px 26px;
  }
  .fields label {
    margin: 0;
    cursor: pointer;
  }
  .toggle,
  .interval,
  .ask {
    border-top: 1px solid var(--line);
    margin: 0;
    padding: 13px 0;
  }
  .interval input {
    width: 110px;
  }
  small {
    display: block;
    line-height: 1.55;
  }
  fieldset small,
  .actions {
    margin: 10px 0 14px;
  }
  p {
    margin: 12px 0;
  }
</style>
