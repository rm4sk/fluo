<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { onMount, untrack } from "svelte";
  import { ArrowLeft, Image, Search } from "@lucide/svelte";
  import { tr } from "./i18n.svelte";
  import { artRequest, gridSearch, type ArtKind } from "./art";
  import type { Game } from "./catalog";
  import SteamGridKey from "./SteamGridKey.svelte";

  type Match = { id: number; name: string; year: number | null };
  type Picture = { width: number; height: number; author: string; style: string };
  let { game, kind, busy = $bindable(false), saved, back }: {
    game: Game;
    kind: ArtKind;
    busy?: boolean;
    saved: () => Promise<void>;
    back: () => void;
  } = $props();

  const target = untrack(() => artRequest(game, kind));
  let query = $state(untrack(() => game.title.slice(0, 180)));
  let keys = $state(false);
  let loading = $state(true);
  let matches = $state.raw<Match[] | null>(null);
  let images = $state.raw<Picture[] | null>(null);
  let selected = $state(-1);
  let current = $state(-1);
  let ready = $state(false);
  let src = $state("");
  let error = $state("");
  let ticket = $state("");

  function release() {
    if (src) URL.revokeObjectURL(src);
    src = error = "";
    ready = false;
    current = -1;
  }
  function stop() {
    if (ticket) void invoke("grid_close", { ticket }).catch(() => {});
    ticket = "";
    release();
    matches = images = null;
    selected = -1;
    loading = false;
  }
  onMount(() => {
    void invoke<boolean>("grid_key_status")
      .then((exists) => { keys = !exists; })
      .catch((reason) => { error = tr(String(reason)); })
      .finally(() => { loading = false; });
    return stop;
  });

  async function run(task: () => Promise<void>) {
    const id = ticket;
    loading = true;
    try {
      await task();
    } catch (reason) {
      if (ticket === id) error = tr(String(reason));
    } finally {
      if (ticket === id) loading = false;
    }
  }
  function search(term: string | null) {
    if (busy || loading) return;
    const args = gridSearch(target, crypto.randomUUID(), term);
    if (!args) return;
    stop();
    ticket = args.ticket;
    void run(async () => {
      const results = await invoke<Match[]>("grid_search", args);
      if (ticket === args.ticket) matches = results;
      else void invoke("grid_close", { ticket: args.ticket }).catch(() => {});
    });
  }
  function list(index: number) {
    if (busy || loading || !matches?.[index]) return;
    release();
    const id = ticket;
    selected = index;
    void run(async () => {
      const result = await invoke<Picture[]>("grid_images", { ticket, index });
      if (ticket === id) images = result;
    });
  }
  function show(index: number) {
    if (busy || loading || !images?.[index]) return;
    release();
    current = index;
    const id = ticket;
    void run(async () => {
      const bytes = await invoke<ArrayBuffer>("grid_preview", { ticket, index });
      if (ticket === id) src = URL.createObjectURL(new Blob([bytes], { type: "image/png" }));
    });
  }
  function previous() {
    if (busy) return;
    if (loading) stop();
    else if (images) {
      release();
      images = null;
    } else back();
  }
  async function save() {
    if (busy || loading || !ready || !ticket) return;
    busy = true;
    try {
      await invoke("grid_save", { ticket });
      stop();
      await saved();
    } catch (reason) {
      stop();
      error = tr(String(reason));
    } finally {
      busy = false;
    }
  }
</script>

<div class="head">
  <button aria-label={tr("Назад")} disabled={busy} onclick={previous}><ArrowLeft /></button>
  <strong>SteamGridDB</strong>
  {#if images && matches}
    <small>{matches[selected].name}</small>
  {:else if !keys}
    <button class="key" disabled={busy || loading} onclick={() => { stop(); keys = true; }}>{tr("Ключ SteamGridDB")}</button>
  {/if}
</div>
{#if keys}
  <SteamGridKey connected={() => (keys = false)} />
{:else if images}
  {#if images.length}
    <div class="columns">
      <div class="list" role="group" aria-label={tr("Изображения SteamGridDB")}>
        {#each images as image, i (i)}
          <button class={{ active: i === current }} aria-pressed={i === current} disabled={loading || busy} onclick={() => show(i)}>
            <strong>{image.width}×{image.height}</strong>
            <small>{[image.author, image.style].filter(Boolean).join(" · ") || "#" + (i + 1)}</small>
          </button>
        {/each}
      </div>
      <div class="picture">
        {#if loading}<small role="status">{tr("Загрузка изображения…")}</small>
        {:else if src}
          <img {src} alt={kind === "cover" ? tr("Обложка") : tr("Баннер")} onload={() => (ready = true)}
            onerror={() => { error = tr("Изображение недоступно"); ready = false; }} />
        {:else}<small>{tr("Выберите изображение для просмотра.")}</small>{/if}
      </div>
    </div>
    {#if !loading}
      <button class="primary save" disabled={busy || !ready} onclick={save}><Image />
        {kind === "cover" ? tr("Сделать обложкой") : tr("Сделать баннером")}
      </button>
    {/if}
  {:else}<p>{tr("Подходящих изображений нет.")}</p>{/if}
{:else}
  <p>{tr("При поиске Fluo отправит в SteamGridDB введённое название или номер игры в Steam.")}</p>
  <form onsubmit={(e) => { e.preventDefault(); search(query); }}>
    <input type="search" aria-label={tr("Название игры")} maxlength="180" disabled={busy || loading} bind:value={query} oninput={stop} />
    <button class="primary" type="submit" disabled={busy || loading || !query.trim()}><Search />{tr("Найти")}</button>
    {#if game.steam_id}
      <button type="button" disabled={busy || loading} onclick={() => search(null)}>Steam #{game.steam_id}</button>
    {/if}
  </form>
  {#if matches}
    <div class="list games">
      {#each matches as match, i (match.id)}
        <button class={{ active: i === selected }} disabled={busy || loading} onclick={() => list(i)}>
          <strong>{match.name}</strong><small>{match.year ?? "#" + match.id}</small>
        </button>
      {:else}<small>{tr("Ничего не найдено")}</small>{/each}
    </div>
  {/if}
{/if}
{#if loading && ticket}<button class="save" onclick={stop}>{tr("Отменить загрузку")}</button>{/if}
{#if error}<div class="alert" role="alert">{error}</div>{/if}

<style>
  .head, form { display: flex; align-items: center; flex-wrap: wrap; gap: 8px; margin: 12px 0; }
  .head small { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; flex: 1; }
  .key, .save { margin-left: auto; }
  .save, .alert { margin-top: 12px; }
  form input { flex: 1; min-width: 120px; }
  form button { padding: 8px 12px; }
  .list { overflow: auto; }
  .list button { width: 100%; text-align: left; justify-content: space-between; }
  .games { max-height: 32dvh; }
  .columns { display: grid; grid-template: minmax(0,1fr) / minmax(0,0.8fr) minmax(0,1fr); height: clamp(180px,44dvh,332px); gap: 12px; }
  .columns button { display: grid; gap: 2px; grid-template-columns: minmax(0,1fr); }
  .picture { display: grid; grid-template: minmax(0,1fr) / minmax(0,1fr); place-items: center; overflow: hidden; background: var(--input); border-radius: 12px; border: 1px solid var(--line); }
  .picture img { width: 100%; height: 100%; object-fit: contain; }
  .picture small { text-align: center; padding: 14px; }
</style>
