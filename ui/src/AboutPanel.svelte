<script lang="ts">
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { Check, Copy, ExternalLink, FolderOpen, RefreshCw } from "@lucide/svelte";
  import { releases } from "./releases.svelte";
  import { locale, tr } from "./i18n.svelte";
  import logo from "../../Fluo.App/Assets/fluo.png";

  let { isolated, releaseHint }: { isolated: boolean; releaseHint: string } = $props();

  const labels = {
    data: "Папка данных",
    app: "Папка программы",
    backup: "Резервные копии",
    automatic: "Автоматические копии",
    covers: "Обложки",
    banners: "Баннеры",
    screenshots: "Скриншоты",
  } as const;
  type Kind = keyof typeof labels;
  type Info = { version: string; arch: string; folders: Record<Kind, string | null> };
  const keys = Object.keys(labels) as Kind[];
  let info = $state.raw<Info>();
  const locations = $derived.by(() => {
    const folders = info?.folders;
    if (!folders) return [];
    return keys
      .filter((kind) => kind !== "automatic" || !folders.automatic || folders.automatic !== folders.backup)
      .map((kind) => ({ kind, path: folders[kind] }));
  });
  let copied = $state<Kind | null>(null);
  let busy = $state(false);
  let issue = $state("");
  let timer: ReturnType<typeof setTimeout>;

  async function run(action: () => Promise<void>) {
    if (busy) return;
    busy = true;
    copied = null;
    clearTimeout(timer);
    issue = "";
    try {
      await action();
    } catch (e) {
      issue = tr(String(e));
    } finally {
      busy = false;
    }
  }

  const release = $derived(releases.result);

  function refresh() {
    void run(async () => {
      info = await invoke<Info>("preview_info");
    });
  }

  function copy(kind: Kind, path: string) {
    void run(async () => {
      try {
        await navigator.clipboard.writeText(path);
      } catch {
        issue = tr("Не удалось скопировать путь");
        return;
      }
      copied = kind;
      timer = setTimeout(() => (copied = null), 2400);
    });
  }

  onMount(() => {
    refresh();
    void releases.configure();
    return () => clearTimeout(timer);
  });
</script>

<div class="panel about">
  <div class="top">
    <img src={logo} alt="" draggable="false" width="46" height="46" />
    <div>
      <h2>{isolated ? "Fluo Rust Preview" : "Fluo"}</h2>
      {#if info}
        <small>{info.version} · Windows {info.arch === "x86_64" ? "x64" : info.arch} · MIT</small>
      {/if}
    </div>
    <button class="active" disabled={busy} onclick={() => run(() => invoke<void>("open_project"))}>
      <ExternalLink />GitHub
    </button>
  </div>
  <div class="releases">
    <div class="section-title">
      <h3>{tr("Выпуски Fluo")}</h3>
      <div class="actions">
        <button disabled={releases.checking || releases.saving} onclick={() => releases.check()}>
          <RefreshCw />{releases.checking ? tr("Проверяем…") : tr("Проверить версию")}
        </button>
        <button disabled={busy} onclick={() => run(() => invoke<void>("open_releases"))}>
          <ExternalLink />{tr("Все выпуски")}
        </button>
      </div>
    </div>
    <label class="toggle">
      {tr("Проверять версию при запуске")}
      <input type="checkbox" role="switch" checked={releases.preferences?.enabled ?? false}
        disabled={!releases.preferences || releases.saving}
        onchange={(event) => {
          const enabled = event.currentTarget.checked;
          event.currentTarget.checked = !enabled;
          void releases.configure({ startup: enabled });
        }} />
    </label>
    <p>{releaseHint}</p>
    {#if releases.preferences?.last_check}
      <p>{tr("Последняя проверка")} · {new Date(releases.preferences.last_check).toLocaleString(locale.language)}</p>
    {/if}
    {#if releases.preferences?.skipped}
      <div class="skip">
        <small>{tr("Пропущена версия")} · {releases.preferences.skipped}</small>
        <button disabled={releases.saving} onclick={() => releases.configure({ skip: null })}>{tr("Вернуть уведомления")}</button>
      </div>
    {/if}
    <div aria-live="polite">
      {#if releases.issue}
        <div class="alert" role="alert">{tr(releases.issue)}</div>
      {:else if release === null}
        <div class="release-result">{tr("Опубликованных версий пока нет.")}</div>
      {:else if release}
        <div class="release-result">
          <strong>{release.newer ? tr("Доступна новая версия") : tr("Более новой версии нет")} · {release.version}</strong>
          {#if release.newer && releases.preferences?.skipped !== release.version}
            <button disabled={releases.saving} onclick={() => releases.configure({ skip: release.version })}>{tr("Пропустить эту версию")}</button>
          {/if}
          {#if release.notes}
            <details>
              <summary>{tr("Что изменилось")}</summary>
              {#if release.title}<h4 dir="auto">{release.title}</h4>{/if}
              <div class="notes" dir="auto">{release.notes}</div>
            </details>
          {/if}
        </div>
      {/if}
    </div>
  </div>
  <div class="section-title">
    <h3>{tr("Папки")}</h3>
    <button onclick={refresh} disabled={busy}><RefreshCw />{tr("Обновить")}</button>
  </div>
  {#if issue}<div class="alert" role="alert">{issue}</div>{/if}
  {#if info}
    <dl>
      {#each locations as { kind, path } (kind)}
        <div class="location">
          <dt>{tr(labels[kind])}</dt>
          <dd class="path" dir="auto">{path || tr("Папка недоступна")}</dd>
          <dd class="actions">
            {#if path}
              <button disabled={busy} onclick={() => copy(kind, path)} title={tr("Копировать путь")}
                aria-label={tr("Копировать путь") + " · " + tr(labels[kind])}>
                {#if copied === kind}<Check />{:else}<Copy />{/if}
              </button>
              <button disabled={busy} title={tr("Открыть папку")}
                aria-label={tr("Открыть папку") + " · " + tr(labels[kind])}
                onclick={() => run(() => invoke<void>("open_preview_folder", { kind }))}>
                <FolderOpen />
              </button>
            {/if}
          </dd>
        </div>
      {/each}
    </dl>
  {/if}
  <div class="notice" role="status">{copied ? tr("Путь скопирован") + " · " + tr(labels[copied]) : ""}</div>
</div>

<style>
  .top, .section-title, .actions {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .top {
    flex-wrap: wrap;
  }
  .top button {
    margin-left: auto;
  }
  h2, h3, p, dl, dd {
    margin: 0;
  }
  h2 {
    font-size: 19px;
  }
  h3 {
    color: var(--text);
    font-size: 16px;
  }
  .releases {
    border-block: 1px solid var(--line);
    padding-block: 14px;
    margin: 16px 0;
  }
  .releases .section-title, .releases .actions {
    flex-wrap: wrap;
  }
  .releases p, .notes {
    font-size: 13px;
    color: var(--sub);
    line-height: 1.5;
  }
  .releases .toggle, .skip {
    display: flex;
    gap: 12px;
    align-items: center;
    justify-content: space-between;
    margin: 10px 0 5px;
  }
  .release-result button {
    margin-inline-start: 10px;
  }
  .release-result {
    margin-top: 12px;
    overflow-wrap: anywhere;
    user-select: text;
  }
  details {
    margin-top: 6px;
  }
  summary {
    color: var(--accent);
    width: fit-content;
    cursor: pointer;
  }
  h4 {
    margin: 9px 0 0;
  }
  .notes {
    margin-top: 6px;
    white-space: pre-wrap;
  }
  .section-title {
    justify-content: space-between;
    padding-bottom: 6px;
  }
  .location {
    display: grid;
    grid-template-columns: minmax(140px, 24%) minmax(0, 1fr) auto;
    gap: 4px 12px;
    align-items: center;
    border-top: 1px solid var(--line);
    padding: 9px 0;
  }
  dt {
    font-weight: 500;
    overflow-wrap: anywhere;
  }
  .path {
    font-size: 13px;
    overflow-wrap: anywhere;
    color: var(--sub);
    user-select: text;
    line-height: 1.45;
  }
  .actions {
    gap: 4px;
  }
  button {
    padding: 7px 10px;
    font-size: 13px;
  }
  .actions button {
    padding: 8px;
  }
  .notice {
    min-height: 18px;
    font-size: 13px;
    color: var(--accent);
  }
  @media (max-width: 1030px) {
    .location {
      grid-template-columns: minmax(0, 1fr) auto;
    }
    .path {
      grid-column: 1;
    }
    .actions {
      grid-column: 2;
      grid-row: 1 / 3;
    }
  }
</style>
