<script lang="ts">
  import { tr } from "./i18n.svelte";
  import type { StatsOptions } from "./activity";
  let {
    prefs,
    save,
    show,
  }: {
    prefs: StatsOptions;
    save: (patch: Partial<StatsOptions>) => Promise<void>;
    show: () => void;
  } = $props();
  const controls = $derived([
    { field: "months", label: tr("Месяцев на графике"), max: 36 },
    { field: "top_genres", label: tr("Жанров в рейтинге"), max: 30 },
  ] as const);
  function update(input: HTMLInputElement, field: (typeof controls)[number]["field"], max: number) {
    const n = input.valueAsNumber;
    if (!Number.isFinite(n)) {
      input.value = String(prefs[field]);
      return;
    }
    const next = Math.max(3, Math.min(max, Math.round(n)));
    input.value = String(next);
    if (next !== prefs[field]) void save({ [field]: next });
  }
</script>

<div class="panel">
  <h3>{tr("Статистика")}</h3>
  <p>
    {tr("Эти настройки действуют только на сводку и графики. Видимость игр в библиотеке сохраняется отдельно.")}
  </p>
  {#each controls as control (control.field)}
    <label class="toggle">
      <div>{control.label}<small>{tr("От 3 до")} {control.max}</small></div>
      <input
        type="number"
        aria-label={control.label}
        min="3"
        max={control.max}
        step="1"
        value={prefs[control.field]}
        onchange={(e) => update(e.currentTarget, control.field, control.max)}
      />
    </label>
  {/each}
  <label class="toggle"
    >{tr("Учитывать скрытые игры")}
    <input
      type="checkbox"
      role="switch"
      checked={prefs.include_hidden}
      onchange={(e) => save({ include_hidden: e.currentTarget.checked })}
    />
  </label>
  <button class="active" onclick={show}>{tr("Открыть статистику")}</button>
</div>

<style>
  small {
    display: block;
    margin-top: 3px;
  }
  input[type="number"] {
    width: 94px;
  }
  button {
    margin-top: 24px;
  }
</style>
