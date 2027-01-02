<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { tr } from "./i18n.svelte";

  type Plan = { config: string; backup: string | null; existing: boolean; stamp: string };
  let { tool, name }: { tool: "emulator" | "remulator"; name: string } = $props();
  let language = $state<"ja-JP" | "ru-RU">("ja-JP");
  let plan = $state<Plan | null>(null);
  let busy = $state(false);
  let saved = $state(false);
  let failure = $state("");

  function reset() {
    plan = null;
    failure = "";
    saved = false;
  }

  async function review() {
    if (busy) return;
    reset();
    busy = true;
    try {
      plan = await invoke<Plan>("plan_locale_profile", { tool, language });
    } catch (error) {
      failure = String(error);
    } finally {
      busy = false;
    }
  }

  async function create() {
    if (busy || !plan || plan.existing || saved) return;
    busy = true;
    try {
      await invoke("add_locale_profile", { tool, language, stamp: plan.stamp });
      saved = true;
    } catch (error) {
      reset();
      failure = String(error);
    } finally {
      busy = false;
    }
  }
</script>

<div class="provision" role="group" aria-label={name}>
  <div class="actions">
    <label>
      {tr("Локаль")}
      <select bind:value={language} disabled={busy} onchange={reset}>
        <option value="ja-JP">{tr("Японская")}</option>
        <option value="ru-RU">{tr("Русская")}</option>
      </select>
    </label>
    <button disabled={busy} onclick={review}>{tr("Проверить профиль")}</button>
  </div>
  <div role="status" aria-live="polite">
    {#if failure}
      <p>{tr(failure)}</p>
    {:else if plan}
      {#if saved}
        <p>{tr("Профиль создан.")}</p>
      {:else if plan.existing}
        <p>{tr("Подходящий профиль уже есть. Менять настройки не нужно.")}</p>
      {:else}
        <p>{tr("Закройте эмулятор перед записью. Fluo добавит профиль без прав администратора.")}</p>
      {/if}
      <code>{plan.config}</code>
      {#if plan.backup}
        <p>{tr("Копия исходного файла")}</p>
        <code>{plan.backup}</code>
      {/if}
    {/if}
  </div>
  {#if plan && !plan.existing && !saved}
    <div class="actions">
      <button class="primary" disabled={busy} onclick={create}>{tr("Создать профиль")}</button>
      <button disabled={busy} onclick={reset}>{tr("Отмена")}</button>
    </div>
  {/if}
</div>

<style>
  .provision {
    margin: 8px 0 16px;
    padding-left: 12px;
    border-left: 2px solid var(--line);
  }
  .actions, label {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
  }
  .actions {
    margin-top: 10px;
  }
  p {
    margin: 8px 0 4px;
    color: var(--sub);
  }
  code {
    display: block;
    font-size: 0.9em;
    overflow-wrap: anywhere;
    user-select: text;
  }
</style>
