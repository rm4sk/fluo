<script lang="ts">
  import { tr, locale } from "./i18n.svelte";
  import type { Series } from "./activity";
  const count = (n: number) => n.toLocaleString(locale.language);
  let {
    title,
    rows,
    value = count,
    labelText = (name: string) => name,
    timeline = false,
    secondary = false,
  }: {
    title: string;
    rows: Series;
    value?: (n: number) => string;
    labelText?: (name: string) => string;
    timeline?: boolean;
    secondary?: boolean;
  } = $props();
  let selected = $state<number | null>(null);
  function showLatest(node: HTMLElement) {
    node.scrollLeft = node.scrollWidth;
  }
  let hover = $state<number | null>(null);
  let peak = $derived(rows.reduce((best, row, i) => (row[1] > rows[best][1] ? i : best), 0));
  let maximum = $derived(rows[peak]?.[1] ?? 0);
  let current = $derived(hover ?? selected ?? peak);
</script>

<div class={["panel chart", { secondary }]}>
  <h2>{title}</h2>
  {#if !maximum}
    <p>{tr("Нет данных")}</p>
  {:else if timeline}
    <div class="summary">{labelText(rows[current][0])}<strong>{value(rows[current][1])}</strong></div>
    <div class="plot" {@attach showLatest}>
      {#each rows as [label, n], i (label)}
        <button
          aria-pressed={i === selected}
          aria-label={labelText(label) + " · " + value(n)}
          title={labelText(label) + " · " + value(n)}
          class={{ current: current === i }}
          onpointerenter={() => (hover = i)}
          onpointerleave={() => (hover = null)}
          onfocus={() => (hover = i)}
          onblur={() => (hover = null)}
          onclick={() => (selected = selected === i ? null : i)}
        >
          <div class="column">
            <i style:height={(n / maximum) * 100 + "%"} style:min-height={n ? "2px" : "0"}></i>
          </div>
          <small>{label}</small>
        </button>
      {/each}
    </div>
  {:else}
    <div class="list">
      {#each rows as [label, n] (label)}
        <div class="entry" title={labelText(label) + " · " + value(n)}>
          <div>{label}</div>
          <div class="track"><i style:width={(n / maximum) * 100 + "%"}></i></div>
          <b>{value(n)}</b>
        </div>
      {/each}
    </div>
  {/if}
</div>

<style>
  .chart {
    min-width: 0;
    --paint: var(--accent);
  }
  .secondary {
    --paint: var(--secondary);
  }
  h2 {
    margin: 0 0 14px;
    font-size: 16px;
  }
  .summary {
    display: flex;
    gap: 8px;
    align-items: baseline;
    color: var(--sub);
    font-size: 13px;
  }
  .summary strong {
    font-size: 17px;
    font-weight: 600;
    color: var(--text);
  }
  .plot {
    display: flex;
    gap: 2px;
    overflow-x: auto;
    scrollbar-width: thin;
    padding: 5px 2px 6px;
  }
  .plot button {
    display: grid;
    justify-items: center;
    flex: 1;
    gap: 6px;
    min-width: 29px;
    padding: 4px 1px;
    border-radius: 4px;
  }
  .plot button:focus-visible {
    outline-offset: -2px;
  }
  .column {
    display: flex;
    align-items: flex-end;
    width: 68%;
    max-width: 35px;
    height: 112px;
    background: var(--panel2);
    border-radius: 5px;
  }
  .column i {
    width: 100%;
    border-radius: 5px 5px 2px 2px;
    background: var(--paint);
    opacity: 0.55;
  }
  .current i {
    opacity: 1;
  }
  .current small {
    color: var(--text);
  }
  .plot small {
    font-size: 11px;
    line-height: 1.35;
    max-width: 32px;
    text-align: center;
  }
  .list {
    display: grid;
    gap: 10px;
    overflow-y: auto;
    max-height: 340px;
    scrollbar-width: thin;
  }
  .entry {
    display: grid;
    grid-template-columns: minmax(0, 1.3fr) minmax(0, 1fr) minmax(4em, auto);
    align-items: center;
    gap: 10px;
    font-size: 13px;
    color: var(--sub);
  }
  .entry div:first-child {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .track,
  .track i {
    display: block;
    height: 7px;
    border-radius: 4px;
    background: var(--panel2);
  }
  .track i {
    background: var(--paint);
  }
  b {
    font-weight: 500;
    color: var(--text);
    text-align: right;
  }
</style>
