<script lang="ts">
  import { tr } from "./i18n.svelte";
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { MessageCircle, Check } from "@lucide/svelte";
  import { validId, disclosure, type DiscordPrefs } from "./discord";
  type Status = { prefs: DiscordPrefs; status: string };
  let prefs = $state<DiscordPrefs | null>(null);
  let latest = $state<Status | null>(null);
  let busy = $state(false);
  let confirm = $state(false);
  let error = $state("");
  let saved = $state("");
  let changed = $derived(
    !!prefs &&
      !!latest &&
      Object.entries(latest.prefs).some(([k, v]) => v !== prefs?.[k as keyof DiscordPrefs]),
  );
  let invalid = $derived(!!prefs && !validId(prefs.application_id.trim()));
  async function read() {
    try {
      const s = await invoke<Status>("discord_status");
      if (busy) return;
      latest = s;
      if (!prefs) prefs = { ...s.prefs };
    } catch (e) {
      error = String(e);
    }
  }
  onMount(() => {
    void read();
    const timer = setInterval(() => void read(), 5000);
    return () => clearInterval(timer);
  });
  async function save() {
    if (!prefs || invalid || busy) return;
    if (prefs.enabled && !confirm) {
      confirm = true;
      return;
    }
    busy = true;
    confirm = false;
    error = "";
    try {
      latest = await invoke<Status>("set_discord", {
        prefs: { ...prefs, application_id: prefs.application_id.trim() },
      });
      prefs = { ...latest.prefs };
      saved = tr("Настройки Discord сохранены.");
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }
</script>

<section class="panel discord" aria-label={tr("Интеграция Discord")}>
  <div class="top">
    <h3><MessageCircle />Discord Rich Presence</h3>
    {#if latest}<small role="status">{tr(latest.status)}</small>{/if}
  </div>
  <p>
    {tr("Показывает активность в профиле Discord через приложение для Windows. После восстановления резервной копии публикацию нужно разрешить заново.")}
  </p>
  {#if prefs}
    <fieldset disabled={busy || confirm}>
      <label class="toggle"
        >{tr("Показывать активность в Discord")}<input
          type="checkbox"
          role="switch"
          bind:checked={prefs.enabled}
        /></label
      >
      {#if prefs.enabled}
        <label class="field"
          >{tr("Когда показывать")}<select bind:value={prefs.mode}
            ><option value="InGame">{tr("Только в игре")}</option><option value="All">{tr("В игре и библиотеке")}</option
            ></select
          ></label
        >
        <label class="toggle"
          >{tr("Название игры")}<input type="checkbox" role="switch" bind:checked={prefs.title} /></label
        >
        <label class="toggle"
          >{tr("Обложка из VNDB")}<input
            type="checkbox"
            disabled={!prefs.title}
            role="switch"
            bind:checked={prefs.cover}
          /></label
        >
        <label class="toggle"
          >{tr("Ссылка на страницу VNDB")}<input
            type="checkbox"
            disabled={!prefs.title}
            role="switch"
            bind:checked={prefs.button}
          /></label
        >
        <label class="toggle"
          >{tr("Количество прочитанных символов")}<input
            type="checkbox"
            role="switch"
            bind:checked={prefs.chars}
          /></label
        >
        <label class="toggle"
          >{tr("Скрывать подробности игр 18+")}<input
            type="checkbox"
            role="switch"
            bind:checked={prefs.hide_sensitive}
          /></label
        >
        <small
          >{tr("Для игр с возрастной отметкой или откровенными изображениями и тегами Fluo покажет «Визуальная новелла». Скрытые игры в статус не попадают.")}</small
        >
        <label class="field"
          >Discord Application ID<input
            inputmode="numeric"
            placeholder={tr("Встроенный ID Fluo")}
            bind:value={prefs.application_id}
          /></label
        >
        {#if invalid}<small role="alert">{tr("Укажите числовой ID или оставьте поле пустым.")}</small>{/if}
      {/if}
    </fieldset>
    {#if confirm}
      <div class="ask">
        <strong>{tr("Разрешить публикацию статуса?")}</strong>
        <p>
          {disclosure(prefs, tr)}{tr(". Discord получит длительность сессии")}{prefs.chars
            ? (" " + tr("и счётчик чтения"))
            : ""}. {prefs.mode === "All" ? tr("Вне игры будет виден статус «В библиотеке».") : ""}
        </p>
        <div class="actions">
          <button class="primary" onclick={save}>{tr("Разрешить публикацию")}</button>
          <button onclick={() => (confirm = false)}>{tr("Отмена")}</button>
        </div>
      </div>
    {:else}
      <div class="actions">
        <button class="primary" onclick={save} disabled={busy || !changed || invalid}
          ><Check />{tr("Сохранить настройки Discord")}</button
        >
        {#if changed}<button
            disabled={busy}
            onclick={() => {
              if (latest) prefs = { ...latest.prefs };
              saved = "";
            }}>{tr("Отменить изменения")}</button
          >
        {:else if saved}<small role="status">{saved}</small>{/if}
      </div>
    {/if}
  {/if}
  {#if error}<p class="alert" role="alert">{error}</p>{/if}
</section>

<style>
  .top,
  .field,
  .actions {
    display: flex;
    align-items: center;
    gap: 12px;
    flex-wrap: wrap;
  }
  .top,
  .field {
    justify-content: space-between;
  }
  .discord h3 {
    margin: 0;
  }
  p {
    margin: 12px 0;
  }
  fieldset {
    border: 0;
    padding: 0;
    min-width: 0;
    margin: 0;
  }
  .toggle,
  .field {
    margin: 0;
    padding: 14px 0;
    border-top: 1px solid var(--line);
  }
  .toggle input {
    flex-shrink: 0;
  }
  .field input,
  select {
    width: min(245px, 100%);
  }
  small {
    display: block;
    max-width: 76ch;
    line-height: 1.55;
  }
  fieldset small {
    margin-bottom: 14px;
  }
  .actions,
  .ask {
    margin-top: 12px;
  }
  .ask {
    border-top: 1px solid var(--line);
    padding-top: 16px;
  }
</style>
