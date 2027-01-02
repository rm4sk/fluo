<script lang="ts" module>
  export type QuickChange = { favorite: boolean } | { hidden: boolean } | { status: number };
  export type GameAction =
    | { type: "details" | "play" | "cover" | "banner" | "launch" | "folder" | "relocate" | "shortcut" | "link" | "vndb" | "steam" | "refresh" }
    | { type: "change"; change: QuickChange }
    | { type: "remove"; exclude: boolean; mediaFolder: string | null; olderStamp: string | null }
    | { type: "collection"; id: number; add: boolean }
    | { type: "create"; name: string };
</script>

<script lang="ts">
  import { tr } from "./i18n.svelte";
  import { tick } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import {
    Play,
    BookOpen,
    Heart,
    ListChecks,
    Folder,
    FolderOpen,
    Gamepad2,
    FolderSearch,
    Monitor,
    Settings2,
    Database,
    Link2,
    ExternalLink,
    RefreshCw,
    Image,
    Eye,
    EyeOff,
    Trash2,
    ArrowLeft,
    ChevronRight,
    Plus,
    Check,
    X,
  } from "@lucide/svelte";
  import { hasSteamApp, type Game } from "./catalog";

  let {
    game,
    collections,
    statuses,
    anchor,
    playing,
    busy,
    steamAvailable,
    close,
    choose,
  }: {
    game: Game;
    collections: { id: number; name: string; games: number[] }[];
    statuses: string[];
    anchor: { x: number; y: number };
    playing: boolean;
    busy: boolean;
    steamAvailable: boolean;
    close: () => void;
    choose: (action: GameAction) => void;
  } = $props();

  let dialog: HTMLDialogElement;
  let page = $state<"main" | "status" | "collections" | "vndb" | "shortcut" | "remove">("main");
  let name = $state("");
  let exclude = $state(true);
  let removeMedia = $state(false);
  type OlderArt = { files: string[]; stamp: string };
  let older = $state.raw<OlderArt | null>(null);
  let includeOlder = $state(false);
  let inspecting = $state(false);
  let reviewFailed = $state(false);
  let generation = 0;

  async function selectMedia(checked: boolean) {
    const current = ++generation;
    removeMedia = checked;
    includeOlder = false;
    reviewFailed = false;
    older = null;
    inspecting = checked;
    if (!checked) return;
    const id = game.id;
    const folder = game.folder;
    try {
      const result = await invoke<OlderArt>("older_art", { game: id, folder });
      if (current !== generation || page !== "remove") return;
      if (id !== game.id || folder !== game.folder || !Array.isArray(result?.files)) {
        reviewFailed = true;
      } else {
        older = result;
      }
    } catch {
      if (current === generation) reviewFailed = true;
    } finally {
      if (current === generation) {
        inspecting = false;
        await tick();
        if (dialog?.open) place();
      }
    }
  }

  function place() {
    const { width, height } = dialog.getBoundingClientRect();
    dialog.style.left = Math.max(12, Math.min(anchor.x, window.innerWidth - width - 12)) + "px";
    dialog.style.top = Math.max(12, Math.min(anchor.y, window.innerHeight - height - 12)) + "px";
  }
  async function show(next: typeof page) {
    if (page === "remove" || next === "remove") void selectMedia(false);
    page = next;
    await tick();
    if (dialog?.open) {
      place();
      dialog.querySelector("button")?.focus({ preventScroll: true });
    }
  }
  function mountMenu(element: HTMLDialogElement) {
    dialog = element;
    dialog.showModal();
    place();
  }
  function act(action: GameAction) {
    dialog.close();
    choose(action);
  }
</script>

<svelte:window onresize={place} />
<dialog {@attach mountMenu} aria-label={(tr("Действия с игрой") + " ") + game.title} onclose={close} closedby="any">
  <div class="top">
    {#if page !== "main"}<button aria-label={tr("Назад к действиям")} onclick={() => show("main")}
        ><ArrowLeft /></button
      >{/if}
    <strong>{game.title}</strong>
    <button aria-label={tr("Закрыть меню")} onclick={() => dialog.close()}><X /></button>
  </div>
  {#if page === "main"}
    <button
      class="start"
      disabled={!playing && (game.missing || !game.exe)}
      onclick={() => act({ type: "play" })}><Play />{playing ? tr("Перейти к игре") : tr("Играть")}</button
    >
    <button onclick={() => act({ type: "details" })}><BookOpen />{tr("Открыть страницу игры")}</button>
    <button onclick={() => act({ type: "folder" })}><FolderOpen />{tr("Открыть папку игры")}</button>
    {#if hasSteamApp(game)}
      <button disabled={!steamAvailable} title={steamAvailable ? undefined : tr("Клиент Steam не найден")}
        onclick={() => act({ type: "steam" })}><Gamepad2 />{tr("Открыть в Steam")}</button>
    {/if}
    <button disabled={busy} onclick={() => act({ type: "relocate" })}><FolderSearch />{tr("Изменить папку игры")}</button>
    <button disabled={playing} onclick={() => act({ type: "launch" })}><Settings2 />{tr("Настройки запуска")}</button>
    <button onclick={() => show("shortcut")}><Monitor />{tr("Ярлык на рабочем столе")}<ChevronRight /></button>
    <hr />
    <button onclick={() => act({ type: "change", change: { favorite: !game.favorite } })}
      ><Heart />{game.favorite ? tr("Убрать из избранного") : tr("В избранное")}</button
    >
    <button onclick={() => show("status")}><ListChecks />{tr("Статус")}<ChevronRight /></button>
    <button onclick={() => show("collections")}><Folder />{tr("Коллекции")}<ChevronRight /></button>
    <hr />
    <button onclick={() => act({ type: "cover" })}><Image />{tr("Изменить обложку")}</button>
    <button onclick={() => act({ type: "banner" })}><Image />{tr("Изменить баннер")}</button>
    {#if game.vndb_id}
      <button onclick={() => show("vndb")}><Database />VNDB<ChevronRight /></button>
    {:else}
      <button onclick={() => act({ type: "link" })}><Link2 />{tr("Найти запись VNDB")}</button>
    {/if}
    <button onclick={() => act({ type: "change", change: { hidden: !game.hidden } })}>
      {#if game.hidden}<Eye />{tr("Показывать в библиотеке")}{:else}<EyeOff />{tr("Скрыть из библиотеки")}{/if}
    </button>
    <hr />
    <button class="danger" disabled={busy} onclick={() => show("remove")}
      ><Trash2 />{tr("Удалить из библиотеки…")}</button
    >
    {#if busy}<small>{tr("Для удаления завершите игру.")}</small>{/if}
  {:else if page === "shortcut"}
    <h3>{tr("Создать ярлык игры?")}</h3>
    <p>{tr("Ярлык появится на рабочем столе. Игра будет запускаться через эту копию Fluo с учётом времени.")}</p>
    <button class="start" onclick={() => act({ type: "shortcut" })}><Monitor />{tr("Создать ярлык")}</button>
    <button onclick={() => dialog.close()}>{tr("Отмена")}</button>
  {:else if page === "vndb"}
    <button onclick={() => act({ type: "vndb" })}><ExternalLink />{tr("Открыть на VNDB")}</button>
    <button onclick={() => act({ type: "link" })}><Link2 />{tr("Изменить привязку VNDB")}</button>
    <button onclick={() => act({ type: "refresh" })}><RefreshCw />{tr("Обновить из VNDB")}</button>
  {:else if page === "status"}
    {#each statuses as title, i (title)}
      <button
        class={{ active: game.status === i }}
        onclick={() => act({ type: "change", change: { status: i } })}
      >
        {title}{#if game.status === i}<Check />{/if}
      </button>
    {/each}
  {:else if page === "collections"}
    {#each collections as c (c.id)}
      <button
        class={{ active: c.games.includes(game.id) }}
        onclick={() => act({ type: "collection", id: c.id, add: !c.games.includes(game.id) })}
      >
        <Folder />{c.name}{#if c.games.includes(game.id)}<Check />{/if}
      </button>
    {/each}
    <form
      onsubmit={(e) => {
        e.preventDefault();
        if (name.trim()) act({ type: "create", name: name.trim() });
      }}
    >
      <input bind:value={name} placeholder={tr("Новая коллекция")} aria-label={tr("Новая коллекция")} required />
      <button aria-label={tr("Создать и добавить игру")} disabled={!name.trim()}><Plus /></button>
    </form>
  {:else}
    <h3>{tr("Удалить из библиотеки?")}</h3>
    <p>
      {tr("Fluo удалит запись, историю сессий, оценку и заметки. Файлы игры и снимки вне хранилища Fluo останутся на диске.")}
    </p>
    <small>{game.folder}</small>
    <label><input type="checkbox" checked={removeMedia} onchange={(e) => selectMedia(e.currentTarget.checked)} />{tr("Безвозвратно удалить обложку, баннер и снимки этой игры из Fluo")}</label>
    {#if removeMedia}
      {#if inspecting}
        <small role="status">{tr("Проверка…")}</small>
      {:else if reviewFailed}
        <small role="status">{tr("Старые изображения проверить не удалось. Они останутся в профиле.")}</small>
      {:else if older?.files.length}
        <div class="older">
          <label><input type="checkbox" bind:checked={includeOlder} />{tr("Удалить также старые обложки и баннеры")}</label>
          <ul>{#each older.files as file (file)}<li>{file}</li>{/each}</ul>
        </div>
      {/if}
    {/if}
    <label><input type="checkbox" bind:checked={exclude} />{tr("Пропускать эту папку при поиске игр")}</label>
    <button onclick={() => dialog.close()}>{tr("Отмена")}</button>
    <button class="danger" disabled={busy || inspecting} onclick={() => act({
      type: "remove", exclude, mediaFolder: removeMedia ? game.folder : null,
      olderStamp: removeMedia && includeOlder && older ? older.stamp : null,
    })}
      ><Trash2 />{removeMedia ? tr("Удалить запись и изображения") : tr("Удалить из библиотеки")}</button
    >
  {/if}
</dialog>

<style>
  dialog {
    position: fixed;
    inset: auto;
    margin: 0;
    width: 282px;
    max-width: calc(100vw - 24px);
    max-height: calc(100vh - 24px);
    overflow: auto;
    background: var(--panel);
    color: var(--text);
    border: 1px solid var(--line);
    border-radius: 12px;
    padding: 7px;
    box-shadow: 0 10px 38px #0003;
    scrollbar-width: thin;
  }
  dialog::backdrop {
    background: transparent;
  }
  .top {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 0 0 4px 6px;
  }
  strong {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  button {
    width: 100%;
    text-align: left;
    padding: 7px 10px;
    overflow-wrap: anywhere;
    line-height: 1.35;
  }
  .top button,
  form button {
    width: auto;
    padding: 6px;
  }
  button :global(svg) {
    flex: none;
    width: 16px;
    height: 16px;
  }
  button :global(svg:last-child:not(:first-child)) {
    margin-left: auto;
  }
  button.start {
    color: var(--accent);
  }
  .danger {
    color: color-mix(in srgb, #e64250 70%, var(--text));
  }
  hr {
    border: none;
    border-top: 1px solid var(--line);
    margin: 4px 6px;
  }
  form,
  label,
  p,
  small,
  h3 {
    margin: 8px;
    display: flex;
    align-items: center;
    gap: 7px;
    overflow-wrap: anywhere;
  }
  label,
  p {
    font-size: 13px;
  }
  .older {
    margin: 8px;
    padding: 1px 0 8px;
    border-radius: 8px;
    background: var(--input);
  }
  .older ul {
    list-style: none;
    margin: 0 8px 0 10px;
    padding: 0;
    max-height: 84px;
    overflow: auto;
    color: var(--sub);
    font-size: 12px;
    overflow-wrap: anywhere;
    scrollbar-width: thin;
  }
  input[type="checkbox"] {
    flex-shrink: 0;
  }
  form input {
    flex: 1;
  }
</style>
