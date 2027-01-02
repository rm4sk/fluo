<script lang="ts">
  import { withFolder } from "./locale";
  import { tr, locale } from "./i18n.svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { onDestroy } from "svelte";
  import BackupSchedule from "./BackupSchedule.svelte";
  import { backupProblem, type BackupRun } from "./backup-schedule";
  import { Archive, Check, FolderOpen, RotateCcw, ShieldCheck } from "@lucide/svelte";

  type CopyInfo = {
    name: string;
    report: {
      games: number;
      files: number;
      bytes: number;
      created: string;
      version: string;
      screenshots: number;
    };
  };
  type SavedCopy = CopyInfo & { path: string };
  type CheckedCopy = CopyInfo & { previous: string };
  let { playing, pendingEdits, onrestored, backupRun, reschedule }: {
    playing: boolean;
    pendingEdits: boolean;
    onrestored: () => Promise<void>;
    backupRun?: BackupRun;
    reschedule: () => Promise<void>;
  } = $props();
  let generation = $state(0);
  let screenshots = $state(true);
  let busy = $state("");
  let message = $state("");
  let issue = $state("");
  let last = $state<SavedCopy | null>(null);
  let checked = $state<CheckedCopy | null>(null);
  let trusted = $state(false);
  let disposed = false;

  async function run(label: string, work: () => Promise<void>) {
    if (busy) return;
    busy = label;
    issue = "";
    message = "";
    try {
      await work();
    } catch (error) {
      issue = String(error);
    } finally {
      busy = "";
    }
  }
  function create() {
    void run(tr("Создаём и проверяем копию…"), async () => {
      last = await invoke<SavedCopy>("create_backup", { screenshots });
      message = tr("Архив сохранён и проверен");
    });
  }
  function inspect(name: string | null) {
    void run(tr("Проверяем архив и базу данных…"), async () => {
      trusted = false;
      checked = await invoke<CheckedCopy | null>("check_backup", { name });
      if (disposed && checked) await invoke("apply_backup", { confirmed: false });
    });
  }
  function apply(confirmed: boolean) {
    void run(confirmed ? tr("Восстанавливаем профиль…") : tr("Отменяем…"), async () => {
      if (!checked) return;
      const previous = checked.previous;
      await invoke("apply_backup", { confirmed });
      checked = null;
      if (confirmed) {
        await onrestored();
        generation++;
        last = null;
        message = withFolder(tr("Библиотека восстановлена. Прежние данные сохранены в папке {folder}."), previous);
      }
    });
  }
  onDestroy(() => {
    disposed = true;
    if (checked && !busy) void invoke("apply_backup", { confirmed: false }).catch(() => {});
  });
</script>

<div class="panel">
  <h3>{tr("Резервная копия библиотеки")}</h3>
  <p>
    {tr("Fluo сохранит настройки, историю, обложки и баннеры. Игры и токен VNDB в архив не входят.")}
  </p>
  <label class="bar"
    ><input type="checkbox" bind:checked={screenshots} disabled={!!busy || !!checked} />{tr("Включить скриншоты")}</label
  >
  <div class="bar">
    <button class="primary" onclick={create} disabled={!!busy || !!checked || playing}
      ><Archive />{tr("Создать копию")}</button
    >
    <button onclick={() => inspect(null)} disabled={!!busy || !!checked}
      ><FolderOpen />{tr("Выбрать архив")}</button
    >
  </div>
  {#if playing}<p>{tr("Для создания копии или восстановления завершите игру.")}</p>{/if}
  {#if last && !checked}
    <div class="saved">
      <strong>{last.path}</strong>
      <button onclick={() => inspect(last?.name ?? null)} disabled={!!busy}
        ><ShieldCheck />{tr("Проверить копию")}</button
      >
    </div>
  {/if}
  {#if busy || message}<div class="result" role="status">
      {#if message}<Check />{/if}{busy || message}
    </div>{/if}
  {#if issue}<div class="alert" role="alert">{backupProblem(issue, tr)}</div>{/if}
</div>
{#if checked}
  <div class="panel confirm">
    <h3><ShieldCheck />{tr("Архив проверен")}</h3>
    <strong>{checked.name}</strong>
    <p>{new Date(checked.report.created).toLocaleString(locale.language)} · Fluo {checked.report.version}</p>
    <div class="metrics">
      <div>{tr("Игр")}<strong>{checked.report.games}</strong></div>
      <div>{tr("Файлов")}<strong>{checked.report.files}</strong></div>
      <div>{tr("Скриншотов")}<strong>{checked.report.screenshots}</strong></div>
    </div>
    <p>
      {withFolder(tr("Fluo заменит текущую библиотеку и настройки. Прежние данные сохранятся в папке {folder}. Файлы игр останутся на месте."), checked.previous)}
    </p>
    <label class="bar"
      ><input type="checkbox" bind:checked={trusted} disabled={!!busy} />{tr("Я доверяю этому архиву и указанным в нём путям запуска игр")}</label
    >
    {#if pendingEdits}<p role="alert">{tr("Несохранённые правки в карточках игр и заметках VNDB будут потеряны.")}</p>{/if}
    <div class="bar">
      <button class="primary" onclick={() => apply(true)} disabled={!trusted || playing || !!busy}
        ><RotateCcw />{tr("Восстановить")}</button
      >
      <button onclick={() => apply(false)} disabled={!!busy}>{tr("Отмена")}</button>
    </div>
  </div>
{/if}

{#if !checked}
  {#key generation}<BackupSchedule disabled={!!busy} {backupRun} {reschedule} />{/key}
{/if}

<style>
  .saved,
  .result {
    display: flex;
    align-items: center;
    gap: 12px;
    flex-wrap: wrap;
    overflow-wrap: anywhere;
  }
  .saved {
    padding: 10px 0;
    border-top: 1px solid var(--line);
    justify-content: space-between;
  }
  .result {
    overflow-wrap: anywhere;
    color: var(--accent);
  }
  .confirm {
    margin-top: 16px;
    overflow-wrap: anywhere;
  }
  .metrics {
    margin: 12px 0;
  }
  .metrics strong {
    font-size: 20px;
  }
  .bar input {
    width: 17px;
    height: 17px;
    margin: 0;
  }
</style>
