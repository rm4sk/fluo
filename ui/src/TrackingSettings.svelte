<script lang="ts">
  import LocaleProfiles from "./LocaleProfiles.svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { tr } from "./i18n.svelte";
  import { numeric, trackingPatch, type Tracking, type NumericField, type Tools } from "./playback";
  let {
    prefs,
    save,
    tools,
    saveTool,
    launch,
  }: {
    prefs: Tracking;
    tools: Tools;
    saveTool: (patch: Partial<Tools>) => Promise<void>;
    save: (patch: Partial<Tracking>) => Promise<void>;
    launch: boolean;
  } = $props();
  const toggles = $derived([
    ["minimize", tr("Сворачивать Fluo после запуска игры")],
    ["restore", tr("Восстанавливать окно Fluo после выхода")],
    ["confirm_force_kill", tr("Спрашивать перед принудительным завершением игры")],
    ["set_playing", tr("Менять статус на «Прохожу» при первом запуске")],
  ] as const);
  const programs = $derived([
    ["emulator", "Locale Emulator", tr("Папка или LEProc.exe")],
    ["remulator", "Locale Remulator", tr("Папка или LRProc.exe")],
    ["ntleas", "Ntleas", tr("Папка с x86 и x64 или ntleas.exe")],
    ["ja_args", tr("Аргументы Ntleas · японская локаль"), '"C932" "L1041" "FMS PGothic" "P4"'],
    ["ru_args", tr("Аргументы Ntleas · русская локаль"), '"C1251" "L1049"'],
  ] as const);
  const sources = $derived({
    manual: tr("Путь указан вручную"),
    system: tr("Найдено в Windows"),
    luna: tr("Из LunaTranslator"),
    missing: tr("Не найдено"),
    invalid: tr("Проверьте путь"),
  });
  type ToolStatus = Record<"emulator" | "remulator" | "ntleas", keyof typeof sources>;
  let expanded = $state(false);
  // Only saved path changes matter. Discovery reads native settings, never arbitrary draft paths.
  const checkedPaths = $derived(
    launch && expanded ? JSON.stringify([tools.emulator, tools.remulator, tools.ntleas]) : null,
  );
  const status = $derived(checkedPaths === null ? null : invoke<ToolStatus>("locale_tool_status"));
  const fields = Object.keys(numeric) as NumericField[];
  function update(input: HTMLInputElement, field: NumericField) {
    const patch = trackingPatch(field, input.valueAsNumber);
    input.value = String(patch?.[field] ?? prefs[field]);
    if (patch && patch[field] !== prefs[field]) void save(patch);
  }
</script>

<div class="panel">
  {#if launch}
    <h3>{tr("Запуск игр")}</h3>
    <p>{tr("Исполняемый файл, аргументы и рабочую папку можно выбрать в карточке каждой игры.")}</p>
    {#each toggles as [field, label] (field)}
      <label class="toggle"
        >{label}
        <input
          type="checkbox"
          role="switch"
          checked={prefs[field]}
          onchange={(e) => save({ [field]: e.currentTarget.checked })}
        />
      </label>
      {#if field === "confirm_force_kill"}
        <p>{tr("Если отключить подтверждение, через 6 секунд после запроса на закрытие Fluo завершит запущенную напрямую игру. Несохранённые данные будут потеряны.")}</p>
      {/if}
    {/each}
    <details bind:open={expanded}>
      <summary>{tr("Эмуляция локали")}</summary>
      <p>
        {tr("Оставьте путь пустым для поиска в Windows и LunaTranslator. Для запуска от администратора или создания профиля укажите путь вручную.")}
      </p>
      {#each programs as [field, label, placeholder] (field)}
        <label class="tool">
          <span>
            {label}
            {#if status && field !== "ja_args" && field !== "ru_args"}
              <small role="status">
                {#await status}
                  {tr("Проверка…")}
                {:then report}
                  {sources[report[field]]}
                {:catch}
                  {tr("Проверка недоступна")}
                {/await}
              </small>
            {/if}
          </span>
          <input
            value={tools[field]}
            {placeholder}
            spellcheck={false}
            onchange={(e) => saveTool({ [field]: e.currentTarget.value.trim() })}
          />
        </label>
        {#if status && (field === "emulator" || field === "remulator") && tools[field]}
          {#key tools[field]}
            {#await status then report}
              {#if report[field] === "manual"}
                <LocaleProfiles tool={field} name={label} />
              {/if}
            {:catch}
              <!-- The status next to the path explains the failure. -->
            {/await}
          {/key}
        {/if}
      {/each}
    </details>
  {:else}
    <h3>{tr("Учёт времени")}</h3>
    <p>{tr("Новые настройки применятся при следующем запуске игры. Время сна компьютера не учитывается.")}</p>
    <label class="toggle"
      >{tr("Только когда окно игры активно")}
      <input
        type="checkbox"
        role="switch"
        checked={prefs.foreground}
        onchange={(e) => save({ foreground: e.currentTarget.checked })}
      />
    </label>
    {#each fields as field (field)}
      <label class="toggle">
        <div>{tr(numeric[field].title)}<small>{tr(numeric[field].hint)}</small></div>
        <div class="amount">
          <input
            type="number"
            aria-label={tr(numeric[field].title)}
            min={numeric[field].min}
            max={numeric[field].max}
            step="1"
            value={prefs[field]}
            onchange={(e) => update(e.currentTarget, field)}
          />
          {tr(numeric[field].unit === "с" ? "сек" : numeric[field].unit)}
        </div>
      </label>
    {/each}
  {/if}
</div>

<style>
  details {
    border-top: 1px solid var(--line);
    margin-top: 12px;
    padding-top: 16px;
  }
  summary {
    cursor: pointer;
    font-weight: 600;
  }
  .tool {
    display: grid;
    grid-template-columns: minmax(150px, 1fr) minmax(220px, 2fr);
    gap: 12px;
    align-items: center;
    margin-top: 12px;
  }
  .tool input {
    min-width: 0;
  }
  .tool > span {
    display: block;
    margin-left: 0;
    font-size: inherit;
  }
  .tool small {
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  small {
    display: block;
    margin-top: 3px;
  }
  input[type="number"] {
    width: 88px;
  }
  .amount {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 132px;
    color: var(--sub);
  }
</style>
