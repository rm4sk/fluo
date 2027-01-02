<script lang="ts">
  import { tr } from "./i18n.svelte";
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { Scaling, X, Copy, Trash2, Check } from "@lucide/svelte";
  import {
    algorithms,
    describeProfile,
    problem,
    saveMode,
    type Profiles,
    type ScaleOptions,
  } from "./scaling";

  let { game = null }: { game?: number | null } = $props();
  let dialog: HTMLDialogElement;
  function attachDialog(node: HTMLDialogElement) {
    dialog = node;
  }
  let data = $state<Profiles>();
  let selected = $state(0);
  let profile = $derived(data?.items.find((p) => p.id === selected));
  let local = $derived(data?.items.find((p) => p.game !== null));
  let draft = $state<ScaleOptions>();
  let dirty = $derived(draft && JSON.stringify(draft) !== JSON.stringify(profile?.options));
  let invalid = $derived(draft ? tr(problem(draft)) : "");
  let mode = $state<"view" | "copy" | "delete">("view");
  let name = $state("");
  let busy = $state(false);
  let message = $state("");
  let error = $state("");

  function select(id: number) {
    selected = id;
    const source = data?.items.find((p) => p.id === id);
    draft = source ? { ...source.options } : undefined;
    mode = "view";
    message = error = "";
  }
  function changeEnabled(input: HTMLInputElement) {
    const next = input.checked;
    // Keep the switch on its last saved value until the command succeeds.
    input.checked = data?.enabled ?? true;
    void run(async () => {
      await invoke("set_upscaler_enabled", { enabled: next });
      if (data) data.enabled = next;
    });
  }

  async function load(id?: number) {
    const next = await invoke<Profiles>("scaling_profiles", { game });
    data = next;
    select(id ?? next.active);
  }
  async function run(action: () => Promise<void>, success = "") {
    if (busy) return;
    busy = true;
    message = error = "";
    try {
      await action();
      message = success;
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }
  onMount(() => {
    if (game === null) void run(load);
  });
  function open() {
    data = undefined;
    dialog.showModal();
    void run(load);
  }
  function save() {
    if (invalid || !draft) return;
    const copying = mode === "copy";
    void run(
      async () => {
        const id = await invoke<number>("save_scaling", {
          profile: selected,
          options: draft,
          destination: saveMode(game, copying ? name : undefined),
        });
        await load(id);
      },
      copying
        ? tr("Профиль создан")
        : game === null
          ? tr("Изменения сохранены")
          : tr("Сохранено только для этой игры"),
    );
  }
  function choose(id: number | null) {
    void run(
      async () => {
        await invoke("choose_scaling", { game, profile: id });
        await load();
      },
      game === null ? tr("Профиль по умолчанию изменён") : tr("Профиль игры изменён"),
    );
  }
  function remove() {
    void run(async () => {
      await invoke("delete_scaling", { profile: selected });
      await load();
    }, tr("Профиль удалён"));
  }
</script>

{#snippet editor()}
  <div class="heading">
    <h3 id="scale-title"><Scaling />{tr("Масштабирование")}</h3>
    {#if game !== null}
      <button
        aria-label={tr("Закрыть настройки масштабирования")}
        disabled={busy}
        onclick={() => dialog.close()}><X /></button
      >
    {/if}
  </div>
  {#if data && profile && draft}
    {#if game === null}
      <div class="master">
        <label class="toggle">
          {tr("Разрешить масштабирование игр")}
          <input type="checkbox" role="switch" checked={data.enabled ?? true} disabled={busy}
            onchange={(e) => changeEnabled(e.currentTarget)} />
        </label>
        <p>{data.enabled === false
          ? tr("Автозапуск, горячая клавиша и кнопки временно отключены. Настройки профилей сохраняются.")
          : tr("Отключение остановит масштабирование во всех запущенных играх.")}</p>
      </div>
    {:else if data.enabled === false}
      <p class="master">{tr("Масштабирование отключено в общих настройках.")}</p>
    {/if}
    <fieldset disabled={busy} onchange={() => (message = "")}>
      <div class="toolbar">
        <label class="picker"
          >{tr("Профиль")}
          <select
            value={selected}
            disabled={dirty || mode !== "view"}
            onchange={(e) => select(Number(e.currentTarget.value))}
          >
            {#each data.items as p (p.id)}
              <option value={p.id}>{describeProfile(p, data.default, tr)}</option>
            {/each}
          </select>
        </label>
        {#if mode === "view"}
          {#if game === null}
            {#if selected !== data.default}
              <button disabled={dirty} onclick={() => choose(selected)}>{tr("По умолчанию")}</button>
            {/if}
            <button
              onclick={() => {
                name = tr("Копия —") + " " + profile?.name;
                mode = "copy";
                message = "";
              }}
            >
              <Copy />{tr("Создать копию")}
            </button>
          {:else if data.assigned !== null && local?.id !== data.assigned}
            <button disabled={dirty} onclick={() => choose(null)}
              >{local ? tr("Вернуть личный") : tr("Вернуть общий")}</button
            >
          {/if}
          {#if !profile.builtin && (game === null || profile.game === game)}
            <button
              aria-label={tr("Удалить профиль")}
              title={tr("Удалить профиль")}
              disabled={dirty}
              onclick={() => (mode = "delete")}><Trash2 /></button
            >
          {/if}
        {/if}
      </div>
      {#if mode === "delete"}
        <div class="toolbar confirm">
          <div>
            {tr("Удалить «")}{profile.name}»?
            {#if profile.users || profile.id === data.default}<small
                >{tr("Игры без назначения будут использовать личный профиль или профиль по умолчанию.")}</small
              >{/if}
          </div>
          <button onclick={() => (mode = "view")}>{tr("Отмена")}</button>
          <button class="danger" onclick={remove}>{tr("Удалить профиль")}</button>
        </div>
      {:else}
        {#if mode === "copy"}
          <div class="toolbar confirm">
            <label class="picker">{tr("Название копии")}<input maxlength="128" bind:value={name} /></label>
            <button onclick={() => (mode = "view")}>{tr("Отмена")}</button>
            <button class="primary" disabled={!name.trim() || !!invalid} onclick={save}
              >{tr("Создать профиль")}</button
            >
          </div>
        {:else if game !== null}
          <small
            >{tr("Сейчас используется «")}{data.items.find((p) => p.id === data?.active)?.name}{tr("». Изменения параметров сохранятся только для этой игры.")}</small
          >
        {:else}
          <small
            >{profile.id === data.default
              ? tr("Этот профиль используют все игры без собственных настроек.")
              : tr("Общий профиль можно назначить в карточке игры.")}</small
          >
        {/if}
        <div class="grid">
          <label
            >{tr("Алгоритм")}
            <select bind:value={draft.Algorithm}>
              {#each algorithms as a (a.id)}<option value={a.id}>{a.name}</option>{/each}
            </select>
            <small>{tr(algorithms.find((a) => a.id === draft?.Algorithm)?.hint ?? "")}</small>
          </label>
          <label
            >{tr("Масштаб")}
            <select bind:value={draft.ScaleMode}>
              <option value="fit">{tr("Вписать с сохранением пропорций")}</option>
              <option value="integer">{tr("Целый множитель")}</option>
              <option value="stretch">{tr("Растянуть")}</option>
              <option value="fill">{tr("Заполнить с обрезкой")}</option>
            </select>
          </label>
          {#if draft.Algorithm === "fsr"}
            <label class="sharpen"
              >{tr("Резкость")}
              <input type="range" min="0" max="1" step="0.01" bind:value={draft.Sharpness} />
              <output>{Math.round(draft.Sharpness * 100)}%</output>
            </label>
          {/if}
          <label
            >{tr("Захват окна")}
            <select bind:value={draft.CaptureMethod}>
              <option value="auto">{tr("Автоматически")}</option>
              <option value="wgc">Windows Graphics Capture</option>
              <option value="gdi">GDI</option>
            </select>
          </label>
          <div>
            <div class="size-label">
              {tr("Область вывода")}
              <button
                disabled={draft.TargetWidth === 0 && draft.TargetHeight === 0}
                onclick={() => {
                  if (draft) draft.TargetWidth = draft.TargetHeight = 0;
                }}>{tr("Весь монитор")}</button
              >
            </div>
            <div class="size">
              <input
                aria-label={tr("Ширина в пикселях")}
                type="number"
                min="0"
                max="16384"
                bind:value={draft.TargetWidth}
              />
              ×
              <input
                aria-label={tr("Высота в пикселях")}
                type="number"
                min="0"
                max="16384"
                bind:value={draft.TargetHeight}
              /> {tr("пикс.")}
            </div>
          </div>
        </div>
        {#if invalid}<div class="alert" role="alert">{invalid}</div>{/if}
        <div class="switches">
          <label class="toggle"
            >{tr("Включать при запуске игры")}<input
              type="checkbox"
              role="switch"
              bind:checked={draft.AutoStart}
            /></label
          >
          <label class="toggle"
            >{tr("Вертикальная синхронизация")}<input
              type="checkbox"
              role="switch"
              bind:checked={draft.VSync}
            /></label
          >
        </div>
        <details>
          <summary>{tr("Курсор")}</summary>
          <label class="toggle"
            >{tr("Удерживать курсор в игре")}<input
              type="checkbox"
              role="switch"
              bind:checked={draft.CursorCapture}
            /></label
          >
          <label class="toggle"
            >{tr("Показывать курсор поверх кадра")}<input
              type="checkbox"
              role="switch"
              disabled={!draft.CursorCapture}
              bind:checked={draft.DrawCursor}
            /></label
          >
          <label class="toggle"
            >{tr("Подстраивать скорость под масштаб")}<input
              type="checkbox"
              role="switch"
              disabled={!draft.CursorCapture}
              bind:checked={draft.AdjustCursorSpeed}
            /></label
          >
        </details>
        {#if mode === "view"}
          <div class="toolbar finish">
            {#if message && !dirty}<span role="status"><Check />{message}</span>{/if}
            {#if dirty}<button onclick={() => select(selected)}>{tr("Отменить правки")}</button>{/if}
            {#if game !== null && !dirty}
              <button
                class="primary"
                disabled={data.assigned === selected}
                onclick={() => choose(selected)}>{tr("Назначить профиль")}</button
              >
            {:else}
              <button class="primary" disabled={!dirty || !!invalid} onclick={save}
                >{game === null ? tr("Сохранить изменения") : tr("Сохранить для игры")}</button
              >
            {/if}
          </div>
        {/if}
      {/if}
    </fieldset>
  {:else if busy}
    <p role="status">{tr("Загрузка профилей…")}</p>
  {/if}
  {#if error}<div class="alert" role="alert">{error}</div>{/if}
{/snippet}

{#if game === null}
  <section class="panel preferences" aria-label={tr("Масштабирование")}>{@render editor()}</section>
{:else}
  <button onclick={open}><Scaling />{tr("Масштабирование")}</button>
  <dialog
    {@attach attachDialog}
    aria-labelledby="scale-title"
    oncancel={(e) => {
      if (busy) e.preventDefault();
    }}
  >
    {@render editor()}
  </dialog>
{/if}

<style>
  /* Hallmark · Fluo · native settings */
  /* Keep the active profile and save action in view. */
  .heading,
  .toolbar,
  .size-label,
  .size,
  .sharpen {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .heading,
  .size-label {
    justify-content: space-between;
  }
  .heading {
    margin-bottom: 16px;
  }
  .heading h3 {
    margin: 0;
    color: var(--text);
    font-size: 16px;
  }
  .heading :global(svg),
  .finish span {
    color: var(--accent);
  }
  dialog {
    width: min(745px, 92vw);
    max-height: 90dvh;
    padding: 24px;
    background: var(--panel);
    border: 1px solid var(--line);
    color: var(--text);
    border-radius: 14px;
  }
  dialog::backdrop {
    background: color-mix(in srgb, var(--sidebar) 70%, transparent);
  }
  fieldset {
    border: 0;
    padding: 0;
    margin: 0;
    min-width: 0;
    container-type: inline-size;
  }
  .toolbar {
    flex-wrap: wrap;
    gap: 8px;
  }
  .picker {
    display: flex;
    flex: 1 1 270px;
    align-items: center;
    gap: 12px;
    min-width: 0;
  }
  .picker select,
  .picker input,
  .size input {
    flex: 1;
    min-width: 0;
    width: 0;
  }
  .confirm {
    margin-top: 12px;
  }
  .confirm div {
    flex: 1;
    overflow-wrap: anywhere;
  }
  .danger {
    color: var(--danger);
  }
  small {
    display: block;
    margin-top: 4px;
    overflow-wrap: anywhere;
  }
  .grid,
  .switches {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 16px 32px;
  }
  .grid {
    margin: 16px 0;
    border-top: 1px solid var(--line);
    padding-top: 16px;
  }
  .grid label {
    display: block;
    min-width: 0;
  }
  .grid select {
    width: 100%;
    display: block;
    margin-top: 8px;
  }
  .grid .sharpen {
    display: flex;
    grid-column: 1/-1;
    gap: 12px;
  }
  .sharpen input {
    flex: 1;
    padding: 0;
    cursor: pointer;
  }
  output {
    font-variant-numeric: tabular-nums;
    min-width: 4ch;
    text-align: end;
  }
  .size-label button {
    padding: 0 8px;
    font-size: 12px;
    color: var(--accent);
  }
  .size {
    margin-top: 8px;
    color: var(--sub);
  }
  .size input {
    color: var(--text);
  }
  .toggle {
    margin: 0;
    padding: 12px 0;
    border: 0;
  }
  .master {
    padding-bottom: 14px;
    margin: 0 0 14px;
    border-bottom: 1px solid var(--line);
  }
  .master p, p.master {
    color: var(--sub);
    font-size: 13px;
    line-height: 1.5;
  }
  .master p {
    margin: 0;
  }
  .master .toggle {
    padding: 0 0 5px;
  }
  .toggle input {
    flex: none;
  }
  .switches,
  details,
  .finish {
    border-top: 1px solid var(--line);
  }
  details {
    padding: 12px 0;
  }
  summary {
    cursor: pointer;
    color: var(--sub);
  }
  summary:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 4px;
  }
  summary:active {
    color: var(--accent);
  }
  input:disabled {
    background: var(--line);
    color: var(--sub);
    cursor: default;
  }
  .finish {
    justify-content: flex-end;
    padding-top: 16px;
  }
  .finish span {
    margin-right: auto;
  }
  @container (max-width:620px) {
    .grid,
    .switches {
      grid-template-columns: 1fr;
    }
    .switches {
      gap: 0;
    }
    .toggle {
      padding: 8px 0;
    }
  }
</style>
