<script lang="ts">
  import { tr } from "./i18n.svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { onDestroy } from "svelte";
  import { Images, X } from "@lucide/svelte";
  import type { ArtReport } from "./maintenance";

  let {
    game,
    vn,
    refresh,
    disabled,
  }: {
    game: number;
    vn: string;
    refresh: () => Promise<void>;
    disabled: boolean;
  } = $props();
  let dialog: HTMLDialogElement;
  function attach(node: HTMLDialogElement) {
    dialog = node;
  }
  let available = $state<{ cover: boolean; banner: boolean } | null>(null);
  let cover = $state(false);
  let banner = $state(false);
  let notice = $state("");
  let error = $state("");
  let token = $state("");
  let pendingCancel = $state(false);
  let generation = 0;

  async function open() {
    const current = ++generation;
    available = null;
    notice = "";
    error = "";
    dialog.showModal();
    try {
      const data = await invoke<{ cover: boolean; banner: boolean }>("vn_art_status", { game, vn });
      if (current !== generation) return;
      available = data;
      cover = data.cover;
      banner = data.banner;
    } catch (e) {
      if (current === generation) error = String(e);
    }
  }

  async function download() {
    if (token || (!cover && !banner)) return;
    const job = crypto.randomUUID();
    token = job;
    error = "";
    notice = "";
    try {
      const result = await invoke<ArtReport>("fetch_vn_art", { game, vn, cover, banner, token: job });
      if (result.saved) await refresh();
      if (token !== job) return;
      if (result.saved) notice = tr("Изображений сохранено —") + " " + result.saved + ".";
      if (result.cancelled || pendingCancel) notice = (notice + " " + tr("Загрузка остановлена.")).trim();
      else if (result.failed)
        error = tr("Не удалось загрузить все выбранные файлы. Проверьте подключение и повторите попытку.");
      else if (!result.saved) error = tr("Сведения об игре изменились. Откройте окно заново.");
      else dialog.close();
    } catch (e) {
      if (token === job) error = String(e);
    } finally {
      if (token === job) {
        token = "";
        pendingCancel = false;
      }
    }
  }
  async function cancel() {
    if (!token || pendingCancel) return;
    pendingCancel = true;
    try {
      await invoke("cancel_vn", { token });
    } catch (e) {
      pendingCancel = false;
      error = String(e);
    }
  }
  onDestroy(() => {
    generation++;
    if (token) void invoke("cancel_vn", { token }).catch(() => {});
    token = "";
  });
</script>

<button class="launcher" {disabled} onclick={open}><Images />{tr("Изображения VNDB")}</button>
<dialog
  {@attach attach}
  aria-labelledby="vn-art-title"
  onclose={() => {
    generation++;
  }}
  oncancel={(event) => {
    if (token) {
      event.preventDefault();
      void cancel();
    }
  }}
>
  <header>
    <h2 id="vn-art-title">{tr("Изображения VNDB")}</h2>
    <button aria-label={tr("Закрыть изображения")} disabled={!!token} onclick={() => dialog.close()}
      ><X /></button
    >
  </header>
  {#if available}
    <p>
      {tr("Fluo загрузит выбранные файлы с сервера VNDB. Изображения, которые вы добавили вручную, сохранятся.")}
    </p>
    <label class="toggle">
      <span
        >{tr("Обложка")}<small
          >{available.cover
            ? tr("Основное изображение новеллы")
            : tr("Нет подходящей обложки или выбрана своя")}</small
        ></span
      >
      <input type="checkbox" disabled={!available.cover || !!token} bind:checked={cover} />
    </label>
    <label class="toggle">
      <span
        >{tr("Баннер")}<small
          >{available.banner
            ? tr("Первый подходящий кадр по оценкам VNDB")
            : tr("Нет подходящего кадра или выбран свой баннер")}</small
        ></span
      >
      <input type="checkbox" disabled={!available.banner || !!token} bind:checked={banner} />
    </label>
  {:else if !error}
    <p role="status">{tr("Проверяем сохранённые сведения…")}</p>
  {/if}
  {#if notice}<small role="status">{notice}</small>{/if}
  {#if error}<p class="alert" role="alert">{error}</p>{/if}
  {#if token}<p role="status">{pendingCancel ? tr("Останавливаем…") : tr("Загрузка изображений…")}</p>{/if}
  <footer>
    {#if token}
      <button onclick={cancel} disabled={pendingCancel}>{tr("Отменить загрузку")}</button>
    {:else}
      <button onclick={() => dialog.close()}>{tr("Закрыть")}</button>
      {#if available?.banner || available?.cover}
        <button class="primary" disabled={!cover && !banner} onclick={download}
          >{tr("Загрузить выбранное")}</button
        >
      {/if}
    {/if}
  </footer>
</dialog>
{#if notice}<small role="status">{notice}</small>{/if}

<style>
  .launcher {
    margin-top: 14px;
    color: var(--accent);
    background: var(--soft);
  }
  dialog {
    width: min(480px, 91vw);
    max-height: 90dvh;
    padding: 22px;
    border-radius: 16px;
    border: 1px solid var(--line);
    background: var(--panel);
    color: var(--text);
    scrollbar-width: thin;
  }
  dialog::backdrop {
    background: rgb(0 0 0 / 48%);
  }
  header,
  footer,
  .toggle {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }
  h2 {
    margin: 0;
    font-size: 1.2rem;
  }
  p,
  small {
    line-height: 1.5;
  }
  small {
    display: block;
    margin-top: 3px;
    color: var(--muted);
    font-weight: 400;
  }
  .toggle {
    margin-top: 0;
    padding: 13px 0;
    border-top: 1px solid var(--line);
    font-weight: 600;
    cursor: pointer;
  }
  .toggle span {
    display: block;
    margin: 0;
    color: inherit;
    font-size: inherit;
  }
  .toggle input:disabled {
    cursor: default;
  }
  header,
  footer {
    padding: 0;
  }
  .toggle input {
    flex-shrink: 0;
  }
  .toggle:has(:disabled) {
    cursor: default;
    color: var(--muted);
  }
  footer {
    justify-content: flex-end;
    margin-top: 12px;
    flex-wrap: wrap;
  }
</style>
