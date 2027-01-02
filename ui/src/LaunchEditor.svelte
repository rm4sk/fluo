<script lang="ts">
  import { tr } from "./i18n.svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { FolderOpen, Settings2, X } from "@lucide/svelte";
  import { playable, steamBlocked, steamRoute, type LaunchOptions, type SteamClient } from "./playback";
  import LocalePreview from "./LocalePreview.svelte";
  import LaunchDetection from "./LaunchDetection.svelte";
  let { game, disabled, refresh }: { game: number; disabled: boolean; refresh: () => Promise<void> } =
    $props();
  let dialog: HTMLDialogElement;
  let options = $state<LaunchOptions | null>(null);
  let error = $state("");
  let busy = $state(false);
  const route = $derived(options ? steamRoute(options) : null);
  const client = $derived(route === "client" ? invoke<{ method: SteamClient }>("steam_client") : null);
  function steamHint(game: LaunchOptions, method: SteamClient) {
    switch (steamRoute(game, method)) {
      case "client":
        return tr("Fluo передаст Steam команду запуска и аргументы игры.");
      case "protocol_args":
        return tr("Ссылка Steam запустит игру без аргументов. Чтобы передать их, отключите запуск через Steam.");
      case "protocol":
        return tr("Fluo запустит игру по ссылке Steam.");
      default:
        return tr("Клиент Steam не найден. Fluo запустит игру напрямую.");
    }
  }
  const fields = $derived([
    ["exe", tr("Исполняемый файл"), tr("Игра.exe")],
    ["working_dir", tr("Рабочая папка"), tr("Папка исполняемого файла")],
    ["wrapper", tr("Программа-обёртка"), tr("Прямой запуск")],
  ] as const);
  function show(node: HTMLDialogElement) {
    dialog = node;
    node.showModal();
  }
  export async function open() {
    if (busy || disabled) return;
    busy = true;
    error = "";
    try {
      options = await invoke<LaunchOptions>("launch_options", { game });
    } catch (reason) {
      error = String(reason);
    } finally {
      busy = false;
    }
  }
  async function choose(field: (typeof fields)[number][0]) {
    busy = true;
    error = "";
    try {
      const path = await invoke<string | null>("pick_launch_path", { game, field });
      if (path && options) options[field] = path;
    } catch (reason) {
      error = String(reason);
    } finally {
      busy = false;
    }
  }
  async function apply() {
    if (!options || busy || disabled || !playable(options)) return;
    busy = true;
    error = "";
    try {
      await invoke("set_launch_options", { game, options });
      await refresh();
      dialog.close();
    } catch (reason) {
      error = String(reason);
    } finally {
      busy = false;
    }
  }
</script>

<button class="launcher" onclick={open} disabled={disabled || busy}
  ><Settings2 />{tr("Настройки запуска")}</button
>
{#if !options && error}<div class="alert" role="alert">{tr(error)}</div>{/if}
{#if options}
  <dialog
    {@attach show}
    aria-labelledby="launch-title"
    oncancel={(e) => {
      if (busy) e.preventDefault();
    }}
    onclose={() => {
      options = null;
      error = "";
    }}
  >
    <div class="heading">
      <h2 id="launch-title">{tr("Настройки запуска")}</h2>
      <button aria-label={tr("Закрыть настройки запуска")} disabled={busy} onclick={() => dialog.close()}
        ><X /></button
      >
    </div>
    <p>{options.folder}</p>
    <div class="body">
      {#each fields as [field, label, placeholder] (field)}
        <label for={"launch-" + field}>{label}</label>
        <div class="picker">
          <input id={"launch-" + field} bind:value={options[field]} {placeholder} disabled={busy} />
          <button
            title={(tr("Выбрать ·") + " ") + label}
            aria-label={(tr("Выбрать ·") + " ") + label}
            disabled={busy}
            onclick={() => choose(field)}><FolderOpen /></button
          >
        </div>
        {#if field === "exe"}
          <small>{tr("Выберите файл .exe внутри папки игры.")}</small>
          <LaunchDetection
            {game}
            folder={options.folder}
            exe={options.exe}
            disabled={busy || disabled}
            select={(path) => { if (options) options.exe = path; }}
          />
          <label for="launch-args">{tr("Аргументы игры")}</label>
          <input
            id="launch-args"
            bind:value={options.args}
            disabled={busy}
            placeholder={tr("Необязательно")}
          />
        {/if}
      {/each}
      {#if options.wrapper}
        <label for="tool-args">{tr("Аргументы обёртки")}</label>
        <input
          id="tool-args"
          bind:value={options.wrapper_args}
          disabled={busy}
          placeholder={'"{exe}"'}
        />
        <small>{tr("Путь к игре —")} <code>{'"{exe}"'}</code>{tr(", аргументы игры —")} <code>{"{args}"}</code>.</small>
      {/if}
      <div class="locale">
        <label
          >{tr("Эмуляция локали")}
          <select bind:value={options.locale_method} disabled={busy}>
            <option value={0}>{tr("Отключена")}</option>
            <option value={1}>{tr("Автоматически")}</option>
            <option value={2}>Locale Emulator · x86</option>
            <option value={3}>Locale Remulator</option>
            <option value={4}>Ntleas</option>
          </select>
        </label>
        {#if options.locale_method !== 0}
          <label
            >{tr("Локаль")}
            <select bind:value={options.locale} disabled={busy}>
              <option value="ja-JP">{tr("Японская")}</option>
              <option value="ru-RU">{tr("Русская")}</option>
            </select>
          </label>
        {/if}
      </div>
      {#if options.locale_method !== 0 && options.exe.trim()}
        <LocalePreview {game} {options} />
      {/if}
      <label for="extra">{tr("Дополнительные процессы")}</label>
      <input
        id="extra"
        bind:value={options.extra}
        disabled={busy}
        placeholder={tr("Имена файлов через запятую")}
      />
      <label class="toggle"
        >{tr("Запускать от имени администратора")}
        <input
          type="checkbox"
          role="switch"
          checked={options.admin}
          disabled={busy}
          onchange={(e) => {
            if (options) options.admin = e.currentTarget.checked;
          }}
        />
      </label>
      {#if options.admin}<small
          >{tr("При запуске Windows может запросить подтверждение. Используйте только доверенную программу.")}</small
        >{/if}
      {#if options.steam_id && options.steam_id > 0}
        <label class="toggle"
          >{tr("Запускать через Steam ·")} {options.steam_id}
          <input
            type="checkbox"
            role="switch"
            bind:checked={options.via_steam}
            disabled={busy || steamBlocked(options) || route === "invalid"}
          />
        </label>
        <small role="status" class="steam-info">
          {#if route === "invalid"}
            {tr("Проверьте идентификатор игры Steam. Fluo запустит игру напрямую.")}
          {:else if steamBlocked(options)}
            {tr("Прямой запуск.")} {tr("Для запуска через Steam отключите эмуляцию, обёртку и права администратора.")}
          {:else if route === "direct"}
            {tr("Fluo запустит игру напрямую, без передачи команды в Steam.")}
          {:else if route === "arguments"}
            {tr("Аргументы запуска не подходят для Steam. Сократите их или выберите прямой запуск.")}
          {:else if client}
            {#await client}
              {tr("Проверка клиента Steam…")}
            {:then result}
              {steamHint(options, result.method)}
            {:catch}
              {tr("Если клиент Steam недоступен, Fluo запустит игру напрямую.")}
            {/await}
          {/if}
        </small>
      {/if}
    </div>
    {#if error}<div role="alert" class="alert">{tr(error)}</div>{/if}
    <div class="buttons">
      <button disabled={busy} onclick={() => dialog.close()}>{tr("Отмена")}</button>
      <button class="primary" disabled={busy || disabled || !playable(options)} onclick={apply}
        >{tr("Сохранить запуск")}</button
      >
    </div>
  </dialog>
{/if}

<style>
  .launcher {
    background: var(--soft);
    color: var(--accent);
    font-size: 13px;
  }
  dialog {
    width: min(590px, 90vw);
    max-height: 92dvh;
    background: var(--panel);
    color: var(--text);
    border: 1px solid var(--line);
    border-radius: 16px;
    padding: 24px;
  }
  dialog[open] {
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }
  dialog::backdrop {
    background: rgb(0 0 0 / 0.48);
  }
  .heading,
  .buttons,
  .picker {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .heading {
    justify-content: space-between;
  }
  h2 {
    margin: 0;
  }
  p {
    margin: 0 0 4px;
    font-size: 13px;
  }
  .body {
    overflow: auto;
    scrollbar-width: thin;
    padding: 4px 10px 6px 4px;
    margin-left: -4px;
    min-height: 0;
  }
  label:not(.toggle) {
    display: block;
    font-weight: 600;
    margin: 12px 0 5px;
  }
  input:not([type="checkbox"]) {
    width: 100%;
  }
  .locale {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(175px, 1fr));
    gap: 12px;
  }
  select {
    width: 100%;
    margin-top: 5px;
  }
  .picker button {
    background: var(--soft);
    color: var(--accent);
  }
  .toggle {
    margin-top: 16px;
    padding-top: 12px;
  }
  small {
    display: block;
    margin-top: 5px;
  }
  .buttons {
    justify-content: flex-end;
    margin-top: 16px;
  }
  .alert {
    margin-top: 8px;
    overflow: auto;
    max-height: 84px;
    overflow-wrap: anywhere;
  }
</style>
