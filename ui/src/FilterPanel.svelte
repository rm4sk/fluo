<script lang="ts">
  import { tr, locale } from "./i18n.svelte";
  import { ChevronDown, ChevronRight, Search, X } from "@lucide/svelte";
  import { emptyFilters, type Facets, type Filters } from "./filters";

  let {
    choices,
    filters = $bindable(),
    split,
    count,
  }: {
    choices: Facets;
    filters: Filters;
    split: boolean;
    count: number;
  } = $props();

  const groups = $derived([
    ["genres", tr("Жанры"), tr("Поиск жанра"), tr("Нет жанров")],
    ["tags", tr("Теги VNDB"), tr("Поиск тега"), tr("Нет тегов VNDB")],
  ] as const);
  const ratings = $derived([
    ["vndb", tr("Рейтинг VNDB")],
    ["user", tr("Моя оценка")],
  ] as const);
  let expanded = $state({ genres: true, tags: true });
  let search = $state({ genres: "", tags: "" });
  const needles = $derived({
    genres: search.genres.trim().toLowerCase(),
    tags: search.tags.trim().toLowerCase(),
  });
  function toggle(key: "genres" | "tags", name: string) {
    const active = filters[key];
    filters[key] = active.includes(name) ? active.filter((value) => value !== name) : [...active, name];
  }
  function reset() {
    filters = emptyFilters();
    search = { genres: "", tags: "" };
  }
</script>

<div class={["filters", { split }]} id="library-filters">
  <div class="left">
    {#each groups as [key, title, placeholder, empty] (key)}
      <div class={["group", { expanded: expanded[key] }]}>
        <div class="subhead">
          <button aria-expanded={expanded[key]} onclick={() => (expanded[key] = !expanded[key])}>
            {#if expanded[key]}<ChevronDown />{:else}<ChevronRight />{/if}
            {title}
            {#if filters[key].length}<b>{filters[key].length}</b>{/if}
          </button>
          {#if expanded[key] && choices[key].length}
            <label class="find"
              ><Search /><input
                type="search"
                aria-label={placeholder}
                {placeholder}
                bind:value={search[key]}
              /></label
            >
          {/if}
        </div>
        {#if expanded[key]}
          <div class="chips">
            {#each choices[key].filter(([name]) => name
                .toLowerCase()
                .includes(needles[key])) as [name, n] (name)}
              <button
                aria-pressed={filters[key].includes(name)}
                class={{ active: filters[key].includes(name) }}
                onclick={() => toggle(key, name)}>{name}<span>{n}</span></button
              >
            {:else}
              <small>{needles[key] ? tr("Ничего не найдено") : empty}</small>
            {/each}
          </div>
        {/if}
      </div>
    {/each}
  </div>
  <div class="parameters">
    <strong>{tr("Параметры")}</strong>
    <label
      >{tr("Разработчик")}
      <select bind:value={filters.developer}>
        <option value="">{tr("Любой")}</option>
        {#each choices.developers as name (name)}<option value={name}>{name}</option>{/each}
      </select>
    </label>
    <label
      >{tr("Переводчик")}
      <select bind:value={filters.translator}>
        <option value="">{tr("Любой")}</option>
        {#each choices.translators as name (name)}<option value={name}>{name}</option>{/each}
      </select>
    </label>
    <div class="range">
      {tr("Год выпуска")}
      <input
        inputmode="numeric"
        placeholder={tr("с")}
        aria-label={tr("Год выпуска с")}
        bind:value={filters.yearFrom}
      />
      <input
        inputmode="numeric"
        placeholder={tr("по")}
        aria-label={tr("Год выпуска по")}
        bind:value={filters.yearTo}
      />
    </div>
    <div class="range">
      {tr("Время, ч")}
      <input inputmode="decimal" placeholder={tr("от")} aria-label={tr("Часов от")} bind:value={filters.hoursFrom} />
      <input inputmode="decimal" placeholder={tr("до")} aria-label={tr("Часов до")} bind:value={filters.hoursTo} />
    </div>
    {#each ratings as [key, title] (key)}
      <label class="rating">
        {title}<span>{filters[key] ? (tr("от") + " ") + filters[key].toLocaleString(locale.language, { minimumFractionDigits: 1 }) : tr("Любой")}</span>
        <input aria-label={title} type="range" min="0" max="10" step=".5" bind:value={filters[key]} />
      </label>
    {/each}
    <div class="bottom">
      <label><input type="checkbox" bind:checked={filters.favorite} />{tr("Только избранное")}</label>
      <button onclick={reset} disabled={!count && !search.genres && !search.tags}
        ><X />{tr("Сбросить всё")}</button
      >
    </div>
  </div>
</div>

<style>
  .filters {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 320px;
    gap: 12px;
    margin: 0 0 20px;
    font-size: 13px;
  }
  .filters:not(.split),
  .split .group,
  .split .parameters {
    background: var(--panel);
    border: 1px solid var(--line);
    border-radius: 13px;
  }
  .filters:not(.split) {
    gap: 0;
  }
  .filters:not(.split) .parameters {
    border-left: 1px solid var(--line);
  }
  .filters:not(.split) .group + .group {
    border-top: 1px solid var(--line);
  }
  .left {
    display: flex;
    flex-direction: column;
    min-width: 0;
    gap: 12px;
  }
  .group {
    padding: 10px 14px;
    min-height: 0;
  }
  .expanded {
    flex: 1 1 0;
    display: flex;
    flex-direction: column;
  }
  .subhead,
  .find,
  .parameters label,
  .bottom {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .subhead,
  .bottom {
    justify-content: space-between;
    flex-wrap: wrap;
  }
  button {
    padding: 5px 7px;
    gap: 5px;
    font-size: 13px;
  }
  .subhead button {
    font-size: 14px;
    font-weight: 600;
    color: var(--text);
    padding-left: 0;
  }
  .subhead b {
    color: var(--accent);
  }
  .filters :global(svg) {
    width: 15px;
    height: 15px;
  }
  .find {
    width: min(50%, 180px);
    color: var(--sub);
    position: relative;
  }
  .find :global(svg) {
    position: absolute;
    left: 8px;
    pointer-events: none;
  }
  .find input {
    width: 100%;
    padding: 5px 6px 5px 28px;
    color: var(--text);
  }
  .chips {
    min-height: 0;
    display: flex;
    flex-wrap: wrap;
    align-content: flex-start;
    gap: 6px;
    overflow: auto;
    scrollbar-width: thin;
    padding: 4px;
    margin: 5px -4px 0;
  }
  .chips button {
    min-width: 0;
    max-width: 100%;
    overflow-wrap: anywhere;
    border-color: var(--line);
    font-size: 12px;
  }
  .chips button.active {
    border-color: var(--accent);
  }
  .chips span {
    font-size: 11px;
    color: inherit;
    opacity: 0.8;
  }
  .parameters {
    padding: 16px;
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 10px;
    color: var(--sub);
  }
  .parameters strong {
    font-size: 14px;
    color: var(--text);
  }
  .parameters select,
  .range input {
    color: var(--text);
    padding: 6px 8px;
    width: 100%;
  }
  .parameters select {
    margin-left: auto;
    width: calc(100% - 102px);
  }
  .range {
    display: grid;
    grid-template-columns: 96px 1fr 1fr;
    gap: 6px;
    align-items: center;
  }
  .parameters .rating {
    flex-wrap: wrap;
    gap: 2px;
    justify-content: space-between;
  }
  .rating input {
    width: 100%;
    margin: 0;
    padding: 0;
    cursor: pointer;
  }
  .rating span {
    font-size: 12px;
  }
  .bottom {
    border-top: 1px solid var(--line);
    padding-top: 8px;
  }
  .bottom input {
    margin: 0;
  }
  .bottom button {
    padding-right: 0;
  }
  @media (max-width: 950px) {
    .filters {
      grid-template-columns: minmax(0, 1fr) 294px;
    }
    .parameters,
    .group {
      padding: 10px;
    }
    .find {
      width: 100%;
    }
  }
</style>
