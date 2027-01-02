<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { onMount } from "svelte";
  import { tr } from "./i18n.svelte";

  let { connected }: { connected?: () => void } = $props();
  let stored = $state(false);
  let busy = $state(true);
  let remove = $state(false);
  let value = $state("");
  let error = $state("");

  onMount(() => {
    void invoke<boolean>("grid_key_status")
      .then((result) => { stored = result; })
      .catch((reason) => { error = tr(String(reason)); })
      .finally(() => { busy = false; });
  });
  async function change(deleting: boolean) {
    if (busy || (deleting ? !remove : !value.trim())) return;
    busy = true;
    error = "";
    try {
      const job = deleting ? invoke("grid_key_remove") : invoke("grid_key_save", { value: value.trim() });
      value = "";
      await job;
      stored = !deleting;
      remove = false;
      if (stored) connected?.();
    } catch (reason) {
      error = tr(String(reason));
    } finally {
      busy = false;
    }
  }
</script>

<section class="panel grid-key">
  <h3>SteamGridDB</h3>
  {#if remove}
    <p>{tr("Удалить ключ SteamGridDB из этого профиля?")}</p>
    <div>
      <button disabled={busy} onclick={() => (remove = false)}>{tr("Отмена")}</button>
      <button disabled={busy} onclick={() => change(true)}>{tr("Удалить ключ")}</button>
    </div>
  {:else}
    <p role="status">{stored ? tr("Ключ зашифрован и сохранён в профиле Fluo.") : tr("Для поиска обложек и баннеров нужен ключ SteamGridDB.")}</p>
    <small>steamgriddb.com/profile/preferences/api</small>
    <form onsubmit={(e) => { e.preventDefault(); void change(false); }}>
      <input type="password" maxlength="256" autocomplete="off" disabled={busy}
        aria-label={tr("Ключ SteamGridDB")} placeholder={tr("Ключ SteamGridDB")} bind:value />
      <button class="primary" disabled={busy || !value.trim()} type="submit">
        {stored ? tr("Заменить ключ") : tr("Сохранить ключ")}
      </button>
      {#if stored}
        <button disabled={busy} type="button" onclick={() => { value = ""; remove = true; }}>{tr("Удалить ключ")}</button>
      {/if}
    </form>
  {/if}
  {#if error}<small role="alert">{error}</small>{/if}
</section>

<style>
  .grid-key { margin-top: 16px; }
  h3, p { margin: 0 0 6px; }
  form, div { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; margin-top: 12px; }
  input { min-width: 135px; flex: 1; }
  form button { padding: 8px 12px; }
  [role="alert"] { display: block; margin-top: 8px; }
</style>
