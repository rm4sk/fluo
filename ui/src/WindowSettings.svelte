<script lang="ts">
  import { tr } from "./i18n.svelte";
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { Camera, Keyboard, FolderOpen, RotateCcw, X, Layers } from "@lucide/svelte";
  import {
    actions,
    validOverlayDelay,
    overlayHint,
    labels,
    chordLabel,
    readChord,
    warning,
    suggestion,
    conflict,
    type Action,
    type Options,
  } from "./shortcuts";
  let { page }: { page: "keys" | "shots" | "overlay" } = $props();
  let data = $state<Options | null>(null);
  let bindings = $derived.by(() => {
    const keys = data?.controls.keys;
    return keys
      ? actions.map((action) => ({
          action,
          key: keys[action],
        }))
      : [];
  });
  let saved = $state("");
  let captureKey = $state<Action | null>(null);
  let working = $state(false);
  let error = $state("");
  let message = $state("");
  let problem = $derived(
    data?.controls.enabled && page === "keys"
      ? conflict(data.controls.keys, tr)
      : page === "overlay" && data && !validOverlayDelay(data.overlay.seconds)
        ? tr("Введите целое число от 1 до 60.")
        : "",
  );
  let badQuality = $derived(
    page === "shots" &&
      data &&
      (!Number.isInteger(data.capture.quality) ||
        data.capture.quality < 50 ||
        data.capture.quality > 100),
  );
  function current() {
    return JSON.stringify(
      page === "keys" ? data?.controls : page === "overlay" ? data?.overlay : data?.capture,
    );
  }
  let changed = $derived(!!data && saved !== current());

  async function run(fn: () => Promise<void>) {
    if (working) return;
    working = true;
    error = "";
    message = "";
    try {
      await fn();
    } catch (e) {
      error = String(e);
    } finally {
      working = false;
    }
  }
  async function load() {
    data = await invoke<Options>("window_preferences");
    saved = current();
  }
  onMount(() => {
    void run(load);
  });
  function record(e: KeyboardEvent, action: Action) {
    if (captureKey !== action || !data) return;
    e.stopPropagation();
    if (e.code === "Tab") {
      captureKey = null;
      return;
    }
    e.preventDefault();
    if (e.code === "Escape") {
      captureKey = null;
      return;
    }
    if (e.repeat) return;
    const chord = readChord(e);
    if (!chord) return;
    data.controls.keys[action] = chord;
    captureKey = null;
    error = "";
    message = "";
  }
  function save() {
    if (!data || problem || badQuality) return;
    void run(async () => {
      if (!data) return;
      if (page === "keys") await invoke("save_shortcuts", { controls: $state.snapshot(data.controls) });
      else if (page === "overlay")
        await invoke("save_overlay", { prefs: $state.snapshot(data.overlay) });
      else await invoke("save_screenshots", { prefs: $state.snapshot(data.capture) });
      saved = current();
      message = tr("Настройки сохранены.");
    });
  }
  function folder(reset: boolean) {
    void run(async () => {
      if (!data) return;
      await invoke("screenshots_folder", { reset });
      const result = await invoke<Options>("window_preferences");
      data.folder = result.folder;
      data.unavailable = result.unavailable;
    });
  }
</script>

<section
  class="panel preferences"
  aria-label={page === "keys" ? tr("Горячие клавиши") : page === "overlay" ? tr("Оверлей") : tr("Скриншоты")}
>
  {#if page === "keys"}
    <h3><Keyboard />{tr("Горячие клавиши")}</h3>
    <p>
      {tr("Сочетания действуют во время игры. Выберите кнопку и нажмите новое сочетание. Esc отменяет ввод.")}
    </p>
  {:else if page === "overlay"}
    <h3><Layers />{tr("Оверлей")}</h3>
    <p>
      {tr("Панель показывает время игры и число прочитанных символов. При масштабировании нажмите на счётчик рядом с таймером, чтобы переключиться между символами и FPS до конца сеанса.")}
    </p>
  {:else}
    <h3><Camera />{tr("Скриншоты")}</h3>
    <p>{tr("Делайте снимки окна игры с помощью горячей клавиши или кнопки на странице запущенной игры.")}</p>
  {/if}
  {#if data}
    <fieldset disabled={working} onchange={() => (message = "")}>
      {#if page === "keys"}
        <label class="toggle"
          >{tr("Использовать горячие клавиши")}<input
            type="checkbox"
            role="switch"
            bind:checked={data.controls.enabled}
          /></label
        >
        {#each bindings as { action, key } (action)}
          <div class="binding">
            <div class="row">
              <label class="action"
                ><input
                  type="checkbox"
                  disabled={!data.controls.enabled}
                  bind:checked={key.enabled}
                />{tr(labels[action])}</label
              >
              <div class="tools">
                <button
                  class={{ chord: true, listening: captureKey === action }}
                  aria-label={(tr("Назначить сочетание —") + " ") + tr(labels[action])}
                  disabled={!data.controls.enabled}
                  onclick={() => (captureKey = action)}
                  onblur={() => (captureKey = null)}
                  onkeydown={(e) => record(e, action)}
                >
                  {captureKey === action ? tr("Нажмите клавиши…") : tr(chordLabel(key))}
                </button>
                <button
                  class="clear"
                  aria-label={(tr("Очистить сочетание —") + " ") + tr(labels[action])}
                  title={tr("Очистить")}
                  disabled={!key.key || !data.controls.enabled}
                  onclick={() => {
                    key.key = 0;
                    key.modifiers = 0;
                    message = "";
                  }}><X /></button
                >
              </div>
            </div>
            {#if data.controls.enabled && warning(key)}<small>{tr(warning(key))}</small>{/if}
          </div>
        {/each}
        {#if data.issues.length}<p role="alert" class="alert">
            {tr("Windows не смогла назначить сочетания —")} {data.issues.map((a) => tr(labels[a])).join(", ")}.
          </p>{/if}
        <small>{tr("Индивидуальные сочетания из профиля игры имеют приоритет.")}</small>
        <div class="buttons">
          <button
            onclick={() => {
              if (data) data.controls = structuredClone($state.snapshot(data.defaults));
              message = "";
            }}><RotateCcw />{tr("По умолчанию")}</button
          >
        </div>
      {:else if page === "overlay"}
        <label class="toggle"
          >{tr("Показывать оверлей в игре")}<input
            type="checkbox"
            role="switch"
            bind:checked={data.overlay.enabled}
          /></label
        >
        <label class="toggle"
          >{tr("Скрывать панель автоматически")}<input
            type="checkbox"
            role="switch"
            disabled={!data.overlay.enabled}
            bind:checked={data.overlay.hide}
          /></label
        >
        {#if data.overlay.hide}
          <label class="row"
            >{tr("Задержка скрытия, с")}<input
              type="number"
              min="1"
              max="60"
              step="1"
              disabled={!data.overlay.enabled}
              bind:value={data.overlay.seconds}
            /></label
          >
        {/if}
        <label class="toggle"
          >{tr("Показывать FPS при запуске игры")}<input
            type="checkbox"
            role="switch"
            disabled={!data.overlay.enabled}
            bind:checked={data.overlay.show_fps}
          /></label
        >
        <small>{overlayHint(data.controls, tr)}</small>
        <p>
          {tr("Перетащите панель за левый край. Кнопка с булавкой закрепляет её на месте и отключает автоскрытие. Чтобы увидеть автоматически скрытую панель, наведите курсор на её место.")}
        </p>
      {:else}
        <label class="row"
          >{tr("Формат файла")}
          <select bind:value={data.capture.format}
            ><option value="png">PNG</option><option value="jpg">JPEG</option></select
          >
        </label>
        {#if data.capture.format === "jpg"}
          <label class="row"
            >{tr("Качество JPEG")}
            <div class="slider">
              <input type="range" min="50" max="100" step="1" bind:value={data.capture.quality} /><output
                >{data.capture.quality}%</output
              >
            </div>
          </label>
        {/if}
        <label class="toggle"
          >{tr("Звук при сохранении")}<input
            type="checkbox"
            role="switch"
            bind:checked={data.capture.sound}
          /></label
        >
        <label class="row"
          >{tr("Префикс имени файла")}<input
            type="text"
            placeholder={"{game}_"}
            maxlength="240"
            bind:value={data.capture.prefix}
          /></label
        >
        <small>{tr("Вместо")} <code>{"{game}"}</code> {tr("Fluo подставит название игры.")}</small>
        <small class="example">{suggestion(data.capture.prefix, tr("Лето"), data.capture.format)}</small>
        <div class="folder">
          <b>{tr("Папка скриншотов")}</b>
          <small
            >{data.unavailable
              ? tr("Папка недоступна. Выберите другую папку.")
              : data.folder || data.default_folder}</small
          >
          {#if data.folder}<small
              >{tr("Снимки во внешней папке не входят в резервную копию. Чтобы увидеть их после восстановления, укажите папку снова.")}</small
            >{/if}
          <div class="buttons">
            <button onclick={() => folder(false)}><FolderOpen />{tr("Выбрать папку")}</button>
            {#if data.folder || data.unavailable}<button onclick={() => folder(true)}
                >{tr("Вернуть стандартную")}</button
              >{/if}
          </div>
        </div>
      {/if}
      {#if problem}<div class="alert" role="alert">{problem}</div>{/if}
      <div class="buttons">
        <button class="primary" onclick={save} disabled={!changed || !!problem || !!badQuality}
          >{page === "keys"
            ? tr("Сохранить сочетания")
            : page === "overlay"
              ? tr("Сохранить настройки оверлея")
              : tr("Сохранить настройки снимков")}</button
        >
        {#if changed}<button onclick={() => run(load)}>{tr("Отменить изменения")}</button>{/if}
        {#if message && !changed}<small role="status">{message}</small>{/if}
      </div>
    </fieldset>
  {/if}
  {#if error}<div class="alert" role="alert">{error}</div>{/if}
</section>

<style>
  h3,
  .row,
  .tools,
  .action,
  .buttons,
  .slider {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  h3 {
    margin: 0;
  }
  h3 :global(svg) {
    color: var(--accent);
    width: 20px;
    height: 20px;
  }
  fieldset {
    border: 0;
    min-width: 0;
    padding: 0;
    margin: 0;
  }
  .row,
  .toggle {
    justify-content: space-between;
    margin: 0;
    padding: 14px 0;
    flex-wrap: wrap;
    border-top: 1px solid var(--line);
  }
  .action {
    margin: 0;
  }
  .row select,
  .row input[type="text"] {
    width: min(320px, 100%);
    margin: 0;
  }
  .tools {
    max-width: 100%;
    gap: 6px;
  }
  .chord {
    width: 205px;
    max-width: 100%;
    justify-content: center;
    font-variant-numeric: tabular-nums;
  }
  .listening {
    outline: 2px solid var(--accent);
  }
  .clear {
    padding: 9px;
  }
  .buttons {
    margin-top: 16px;
    flex-wrap: wrap;
  }
  small {
    display: block;
    overflow-wrap: anywhere;
    line-height: 1.55;
  }
  .binding small {
    margin: -6px 0 12px;
  }
  .folder {
    margin: 18px 0;
    border-block: 1px solid var(--line);
    padding: 16px 0;
  }
  .folder small {
    margin-top: 6px;
  }
  .example {
    margin-top: 4px;
    font-variant-numeric: tabular-nums;
  }
  .slider input {
    accent-color: var(--accent);
    width: 185px;
  }
  output {
    width: 4ch;
  }
</style>
