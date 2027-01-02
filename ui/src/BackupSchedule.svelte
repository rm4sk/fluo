<script lang="ts">
  import { tr, locale } from "./i18n.svelte";
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { CalendarClock, FolderOpen, RotateCcw } from "@lucide/svelte";
  import { backupProblem, validPlan, type BackupPreferences, type BackupRun } from "./backup-schedule";

  let {
    disabled,
    backupRun,
    reschedule,
  }: {
    disabled: boolean;
    backupRun?: BackupRun;
    reschedule: () => Promise<void>;
  } = $props();
  let info = $state<BackupPreferences>();
  let busy = $state(false);
  let error = $state("");
  let message = $state("");
  let last = $derived(backupRun?.last ?? info?.last);
  let saved = $state("");
  let dirty = $derived(info && JSON.stringify(info.plan) !== saved);
  let problem = $derived(info && info.plan.enabled && !validPlan(info.plan));

  async function load() {
    info = await invoke<BackupPreferences>("backup_preferences");
    saved = JSON.stringify(info.plan);
  }
  async function run(work: () => Promise<void>) {
    if (busy) return;
    busy = true;
    message = error = "";
    try {
      await work();
    } catch (reason) {
      error = String(reason);
    } finally {
      busy = false;
    }
  }
  onMount(() => {
    void run(load);
  });

  function save() {
    void run(async () => {
      if (!info || problem) return;
      const plan = validPlan(info.plan) ? info.plan : { ...JSON.parse(saved), enabled: false };
      await invoke("save_backup_preferences", { plan });
      await reschedule();
      await load();
      message = info.plan.enabled ? tr("Расписание сохранено") : tr("Автоматические копии выключены");
    });
  }
  function choose(reset: boolean) {
    void run(async () => {
      if (!info) return;
      const draft = { ...info.plan };
      if (!(await invoke<boolean>("backup_destination", { reset }))) return;
      await reschedule();
      await load();
      info.plan = draft;
      message = tr("Папка изменена. Сохраните расписание, чтобы включить копирование.");
    });
  }
</script>

<section class="panel schedule" aria-label={tr("Автоматические копии")}>
  <h3><CalendarClock />{tr("Автоматические копии")}</h3>
  {#if info}
    <fieldset disabled={disabled || busy}>
      <label class="toggle">
        {tr("Проверять расписание при запуске Fluo и каждый час")}
        <input
          type="checkbox"
          role="switch"
          bind:checked={info.plan.enabled}
          onchange={() => (message = "")}
        />
      </label>
      {#if info.needs_confirmation}
        <p>
          {tr("Параметры из архива сохранены. Для запуска на этом компьютере проверьте папку и включите расписание.")}
        </p>
      {/if}
      {#if info.plan.enabled}
        <div class="numbers">
          <label
            >{tr("Интервал в днях")}<input type="number" min="1" max="365" bind:value={info.plan.days} /></label
          >
          <label
            >{tr("Хранить копий")}<input type="number" min="1" max="100" bind:value={info.plan.keep} /></label
          >
        </div>
        {#if problem}
          <div class="alert" role="alert">{tr("Укажите от 1 до 365 дней и от 1 до 100 копий.")}</div>
        {/if}
        <label class="include"
          ><input type="checkbox" bind:checked={info.plan.screenshots} />{tr("Добавлять скриншоты в автокопии")}</label
        >
        <div class="toolbar">
          <div class="folder">{tr("Папка автокопий")}<small>{info.folder}</small></div>
          <button onclick={() => choose(false)}><FolderOpen />{tr("Выбрать папку")}</button>
          {#if info.custom}<button onclick={() => choose(true)}><RotateCcw />{tr("Стандартная папка")}</button
            >{/if}
        </div>
        <small
          >{tr("После проверки новой копии Fluo удаляет лишние автокопии этой библиотеки. Ручные и изменённые архивы сохраняются.")}</small
        >
      {/if}
      <div class="toolbar bottom">
        <small
          >{last
            ? (tr("Последняя автокопия создана") + " ") + new Date(last).toLocaleString(locale.language)
            : tr("Автокопий пока нет")}</small
        >
        <button class="primary" disabled={!dirty || problem} onclick={save}>{tr("Сохранить расписание")}</button>
      </div>
    </fieldset>
  {/if}
  {#if busy}
    <p role="status">{tr("Проверяем расписание…")}</p>
  {:else if error || backupRun?.error}
    <div role="alert" class="alert">{backupProblem(error || backupRun?.error || "", tr)}</div>
  {:else if backupRun?.deferred}
    <p role="status">{tr("Библиотека занята. Fluo повторит проверку через минуту.")}</p>
  {:else if backupRun?.created?.retained_errors}
    <p role="status">{tr("Копия создана. Не все старые архивы удалось удалить.")}</p>
  {:else if message}
    <p role="status">{message}</p>
  {/if}
</section>

<style>
  /* Hallmark · Fluo · native settings */
  /* Separate scheduled files from manual archives. */
  .schedule {
    min-height: 0;
    margin-top: 16px;
  }
  h3 :global(svg) {
    color: var(--accent);
  }
  fieldset {
    min-width: 0;
    border: 0;
    margin: 0;
    padding: 0;
  }
  .toggle {
    border: 0;
    padding: 0;
    margin: 0;
  }
  .toolbar,
  .numbers,
  .include,
  .numbers label {
    display: flex;
    align-items: center;
    gap: 12px;
    flex-wrap: wrap;
  }
  .numbers,
  .toolbar {
    margin: 16px 0;
  }
  .numbers label {
    flex: 1 1 200px;
    justify-content: space-between;
  }
  .numbers input {
    width: 92px;
  }
  .numbers input:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  .numbers input:disabled {
    background: var(--line);
    color: var(--sub);
    cursor: default;
  }
  .include {
    margin: 16px 0;
  }
  .include input {
    margin: 0;
    width: 16px;
    height: 16px;
  }
  .toolbar {
    border-top: 1px solid var(--line);
    padding-top: 16px;
  }
  .folder {
    flex: 1 1 200px;
    min-width: 0;
  }
  small {
    display: block;
    overflow-wrap: anywhere;
  }
  .bottom {
    justify-content: space-between;
    margin-bottom: 0;
  }
  .toolbar button:active {
    outline: 1px solid var(--accent);
  }
  p {
    margin-bottom: 0;
  }
</style>
