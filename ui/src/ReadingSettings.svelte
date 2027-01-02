<script lang="ts">
  import { tr } from "./i18n.svelte";
  import { untrack } from "svelte";
  import { initialReading, problem, type Reading } from "./reading";

  let {
    prefs,
    enabled,
    playing,
    save,
    disable,
  }: {
    prefs: Reading;
    enabled: boolean;
    playing: boolean;
    save: (value: Reading) => Promise<void>;
    disable: () => Promise<void>;
  } = $props();

  let draft = $state(untrack(() => initialReading(prefs, enabled)));
  let busy = $state(false);
  const warning = $derived(tr(problem(draft)));

  async function apply(stop: boolean) {
    if (busy) return;
    busy = true;
    try {
      if (stop) await disable();
      else if (!warning && !playing)
        await save({ ...draft, classic: !draft.mode, url: draft.url.trim() });
    } finally {
      busy = false;
    }
  }
</script>

<section class="panel reader" aria-label={tr("Учёт чтения")}>
  <div class="head">
    <h3>{tr("Учёт чтения")}</h3>
    <span class={{ enabled }}>{enabled ? (playing ? tr("Включён") : tr("При запуске игры")) : tr("Выключен")}</span>
  </div>
  <p>
    {tr("Fluo сохраняет число символов и строк. Текст остаётся на компьютере и не попадает в историю или журналы.")}
  </p>
  {#if enabled}
    <button class="stop" disabled={busy} onclick={() => apply(true)}>{tr("Отключить учёт чтения")}</button>
  {/if}
  {#if playing}
    <small>{tr("Завершите игру, чтобы настроить источники текста.")}</small>
  {:else}
    <details>
      <summary>{tr("Настроить источники текста")}</summary>
      <fieldset disabled={busy}>
        <legend>{tr("Режим учёта")}</legend>
        <label class="field"
          >{tr("Как считать время")}
          <select bind:value={draft.mode}>
            <option value={false}>{tr("По времени игры")}</option>
            <option value={true}>{tr("По чтению")}</option>
          </select>
        </label>
        {#if draft.mode}
          <label class="field"
            >{tr("Пауза без новых строк, с")}
            <input type="number" min="10" max="600" bind:value={draft.afk} />
          </label>
          <small
            >{tr("Отсчёт начинается с первой строки. При паузе Fluo вычтет время после последней строки. Если источник сообщает длительность, учитывается его время.")}</small
          >
        {:else}
          <small>{tr("Символы и строки учитываются отдельно. Время считается по настройкам выше.")}</small>
        {/if}
        <label class="toggle"
          >{tr("Пропускать пунктуацию и символы")}
          <input type="checkbox" role="switch" bind:checked={draft.ignore} />
        </label>
        <h4>{tr("Источники текста")}</h4>
        <label class="toggle"
          >{tr("Буфер обмена")}
          <input type="checkbox" role="switch" bind:checked={draft.clipboard} />
        </label>
        <small
          >{tr("Fluo будет читать новый скопированный текст во время игры, в том числе из других приложений.")}</small
        >
        <label class="toggle"
          >{tr("Локальный сервер WebSocket")}
          <input type="checkbox" role="switch" bind:checked={draft.server} />
        </label>
        {#if draft.server}
          <label class="field"
            >{tr("Порт сервера")}
            <input type="number" min="1024" max="65535" bind:value={draft.port} />
          </label>
          <small
            >{tr("Подключите программу чтения к ws://127.0.0.1:")}{draft.port || "…"}{tr(". Доступ открыт только на этом компьютере.")}</small
          >
        {/if}
        <label class="toggle"
          >{tr("Клиент WebSocket")}
          <input type="checkbox" role="switch" bind:checked={draft.client} />
        </label>
        {#if draft.client}
          <label class="field"
            >{tr("Адрес источника")}
            <input
              type="text"
              spellcheck={false}
              bind:value={draft.url}
              placeholder="ws://127.0.0.1:6677"
            />
          </label>
          <small>{tr("При обрыве связи Fluo повторит подключение автоматически.")}</small>
        {/if}
        <div class="actions">
          <button class="primary" disabled={!!warning} onclick={() => apply(false)}>
            {enabled ? tr("Сохранить настройки чтения") : tr("Включить учёт чтения")}
          </button>
          {#if warning}<small>{warning}</small>{/if}
        </div>
      </fieldset>
    </details>
  {/if}
</section>

<style>
  .reader {
    margin-top: 16px;
  }
  .head,
  .field,
  .actions {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
  }
  .head h3 {
    margin: 0;
  }
  .head span {
    color: var(--sub);
    font-size: 13px;
  }
  .head .enabled {
    color: var(--accent);
  }
  p {
    margin: 10px 0 15px;
  }
  .stop {
    background: var(--soft);
    color: var(--accent);
    margin-bottom: 14px;
  }
  details {
    border-top: 1px solid var(--line);
    padding-top: 14px;
  }
  summary {
    cursor: pointer;
    font-weight: 600;
  }
  fieldset {
    margin: 20px 0 0;
    padding: 0;
    border: 0;
    min-width: 0;
  }
  legend,
  h4 {
    font-weight: 600;
    padding: 0;
    color: var(--accent);
  }
  .field {
    margin: 12px 0;
  }
  .actions {
    justify-content: flex-start;
    margin-top: 18px;
  }
  small {
    display: block;
    line-height: 1.55;
    overflow-wrap: anywhere;
  }
  input[type="number"] {
    width: 100px;
  }
  input[type="text"],
  select {
    width: min(310px, 100%);
  }
</style>
