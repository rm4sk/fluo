<script lang="ts">
  import { onDestroy, untrack } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { Download, FolderOpen, Images, Image, ImagePlus, Library, RotateCcw, X } from "@lucide/svelte";
  import { tr } from "./i18n.svelte";
  import { artRequest, type ArtKind } from "./art";
  import type { Game } from "./catalog";
  import Artwork from "./Artwork.svelte";
  import BannerPicker from "./BannerPicker.svelte";
  import EditionArtPicker from "./EditionArtPicker.svelte";
  import SteamGridPicker from "./SteamGridPicker.svelte";

  let { game, initial, blur, refresh, close }: {
    game: Game;
    initial: ArtKind;
    blur: boolean;
    refresh: () => Promise<void>;
    close: () => void;
  } = $props();

  type Action = "local" | "clear" | "vn" | "restore";
  function proposal(action: Action) {
    return { action, request: artRequest(game, kind), vn: game.vndb_id };
  }

  let kind = $state(untrack(() => initial));
  let pending = $state.raw<ReturnType<typeof proposal> | null>(null);
  let busy = $state(false);
  type Picker = "frames" | "editions" | "grid" | null;
  let browsing = $state<Picker>(null);
  let token = $state("");
  let cancelling = $state(false);
  let error = $state("");
  let notice = $state("");
  const current = $derived(artRequest(game, kind).expected);

  function switchTo(next: ArtKind) {
    if (busy) return;
    kind = next;
    error = notice = "";
    pending = null;
  }

  function ask(action: Action) {
    if (busy) return;
    error = notice = "";
    pending = proposal(action);
  }

  async function apply(choice: ReturnType<typeof proposal>) {
    if (busy) return;
    const { action, request, vn } = choice;
    pending = null;
    error = notice = "";
    busy = true;
    try {
      if (action === "clear") {
        await invoke("clear_art", request);
      } else if (action === "local") {
        if (!(await invoke<boolean>("choose_art", request))) return;
      } else {
        if (!vn) return;
        token = crypto.randomUUID();
        const command = action === "restore" ? "reset_vn_art" : "replace_vn_art";
        if (!(await invoke<boolean>(command, { ...request, vn, token }))) {
          error = tr("В данных VNDB нет подходящего изображения.");
          return;
        }
      }
      token = "";
      await refresh();
      notice = action === "clear" ? tr("Изображение сброшено.") : tr("Изображение обновлено.");
    } catch (reason) {
      error = tr(String(reason));
      await refresh().catch(() => {});
    } finally {
      token = "";
      cancelling = false;
      busy = false;
    }
  }

  async function cancelDownload() {
    if (!token || cancelling) return;
    cancelling = true;
    try {
      await invoke("cancel_vn", { token });
    } catch (reason) {
      cancelling = false;
      error = String(reason);
    }
  }

  function browse(source: Picker) {
    error = notice = "";
    browsing = source;
  }

  async function saved() {
    await refresh();
    browsing = null;
    notice = kind === "banner" ? tr("Баннер обновлён") : tr("Изображение обновлено.");
  }

  function escape(event: Event) {
    if (browsing) {
      event.preventDefault();
      if (!busy) browse(null);
      return;
    }
    if (pending || busy) {
      event.preventDefault();
      pending = null;
      if (token) void cancelDownload();
    }
  }
  onDestroy(() => {
    if (token) void invoke("cancel_vn", { token }).catch(() => {});
  });

  function show(node: HTMLDialogElement) {
    node.showModal();
  }
</script>

<dialog {@attach show} aria-labelledby="art-title" oncancel={escape} onclose={close}>
  <div class="top">
    <div>
      <h2 id="art-title">{tr("Обложка и баннер")}</h2>
      <p>{game.title}</p>
    </div>
    <button aria-label={tr("Закрыть изображения")} disabled={busy} onclick={close}><X /></button>
  </div>
  {#if browsing === "frames"}
    <BannerPicker {game} bind:busy back={() => browse(null)} {saved} />
  {:else if browsing === "editions"}
    <EditionArtPicker {game} {kind} bind:busy back={() => browse(null)} {saved} />
  {:else if browsing === "grid"}
    <SteamGridPicker {game} {kind} bind:busy back={() => browse(null)} {saved} />
  {:else}
  <div class="switch" role="group" aria-label={tr("Изображение")}>
    <button class={{ active: kind === "cover" }} aria-pressed={kind === "cover"} disabled={busy}
      onclick={() => switchTo("cover")}><ImagePlus />{tr("Обложка")}</button>
    <button class={{ active: kind === "banner" }} aria-pressed={kind === "banner"} disabled={busy}
      onclick={() => switchTo("banner")}><Image />{tr("Баннер")}</button>
  </div>
  <div class="layout">
    <div class="preview">
      {#if current.path}
        {#key kind + current.path}
          <div class={{ portrait: kind === "cover", wide: kind === "banner" }}>
            <Artwork {game} {kind} {blur} />
          </div>
        {/key}
      {:else}
        <div class="placeholder"><Image /><small>{tr("Нет изображения")}</small></div>
      {/if}
    </div>
    <div class="actions">
      {#if busy}
        <p role="status">{token ? tr("Загрузка изображения…") : tr("Сохранение…")}</p>
        {#if token}<button disabled={cancelling} onclick={cancelDownload}>{tr("Отменить загрузку")}</button>{/if}
      {:else if pending}
        {#if pending.action === "clear"}
          <strong>{kind === "cover" ? tr("Сбросить обложку?") : tr("Сбросить баннер?")}</strong>
          {#if pending.vn}
            <p>{tr("Загрузите актуальную картинку из VNDB или уберите изображение из карточки без подключения к сети. Текущий файл останется в профиле.")}</p>
          {:else}
            <p>{tr("Картинка исчезнет из карточки. Файл останется в профиле.")}</p>
          {/if}
        {:else}
          <strong>{tr("Загрузить из VNDB")}</strong>
          <p>{tr("Fluo скачает изображение с сервера VNDB. Текущая картинка сменится после успешной загрузки.")}</p>
        {/if}
        {#if pending.action === "clear" && pending.vn}
          <button class="primary" onclick={() => pending && apply({ ...pending, action: "restore" })}>
            <RotateCcw />{tr("Вернуть из VNDB")}
          </button>
          <button onclick={() => pending && apply(pending)}>{tr("Убрать из карточки")}</button>
          <button onclick={() => (pending = null)}>{tr("Отмена")}</button>
        {:else}
          <div class="confirm">
            <button onclick={() => (pending = null)}>{tr("Отмена")}</button>
            <button class="primary" onclick={() => pending && apply(pending)}>
              {pending.action === "clear" ? tr("Сбросить") : tr("Загрузить")}
            </button>
          </div>
        {/if}
      {:else}
        {#if current.custom}<small>{tr("Выбрано вручную")}</small>{/if}
        <button class="primary" onclick={() => apply(proposal("local"))}><FolderOpen />{tr("Выбрать файл")}</button>
        <small>{tr("PNG, JPEG или WebP до 16 МиБ")}</small>
        {#if kind === "banner"}
          <button onclick={() => browse("frames")}>
            <Images />{tr("Выбрать кадр")}
          </button>
        {/if}
        {#if game.vndb_id}
          <button onclick={() => browse("editions")}>
            <Library />{kind === "cover" ? tr("Обложки изданий") : tr("Баннеры изданий")}
          </button>
          <button onclick={() => ask("vn")}><Download />{tr("Загрузить из VNDB")}</button>
        {/if}
        <button onclick={() => browse("grid")}><Images />SteamGridDB</button>
        {#if current.path || current.custom}
          <button onclick={() => ask("clear")}><RotateCcw />{tr("Сбросить")}</button>
        {/if}
      {/if}
    </div>
  </div>
  {#if notice}<small role="status">{notice}</small>{/if}
  {#if error}<div class="alert" role="alert">{error}</div>{/if}
  {/if}
</dialog>

<style>
  dialog {
    width: min(620px, 92vw);
    max-height: 90dvh;
    padding: 22px;
    background: var(--panel);
    border: 1px solid var(--line);
    border-radius: 16px;
    color: var(--text);
    overflow: auto;
    overflow-wrap: anywhere;
  }
  .top, .switch, .confirm {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .top { justify-content: space-between; }
  .top div { min-width: 0; }
  p, h2 { margin: 0; }
  p { font-size: 13px; }
  .top p { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .switch { margin: 16px 0 12px; }
  .confirm { flex-wrap: wrap; }
  .layout {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(210px, 0.9fr);
    gap: 18px;
  }
  .preview {
    display: grid;
    min-height: 212px;
    place-items: center;
    border-radius: 12px;
    background: var(--input);
    border: 1px solid var(--line);
    padding: 12px;
    overflow: hidden;
  }
  .portrait { width: 130px; }
  .wide { width: 100%; }
  .wide :global(.art.banner) { margin: 0; height: auto; aspect-ratio: 16/9; }
  .placeholder { display: grid; justify-items: center; gap: 8px; color: var(--sub); }
  .placeholder :global(svg) { width: 28px; height: 28px; }
  .actions { display: grid; gap: 8px; align-content: center; }
  .actions button { justify-content: center; }
  .actions small { text-align: center; }
  .alert, [role="status"] { margin-top: 12px; display: block; }
  dialog::backdrop { background: rgb(0 0 0 / 0.48); }
</style>
