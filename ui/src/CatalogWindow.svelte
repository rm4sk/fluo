<script lang="ts">
  import { tick, untrack, type Snippet } from "svelte";
  import { tr } from "./i18n.svelte";
  import type { Game } from "./catalog";
  import { catalogTarget, catalogWindow, gridAnchor, gridScroll, type CatalogOffsets, type CatalogViewport } from "./catalogWindow";

  let { games, grid, width, offsets, card }: {
    games: Game[];
    grid: boolean;
    width: number;
    offsets: CatalogOffsets;
    card: Snippet<[Game, number]>;
  } = $props();

  let viewport = $state.raw<CatalogViewport | null>(null);
  const range = $derived(catalogWindow(games.length, viewport));
  const items = $derived(games.slice(range.start, range.end));

  function measure(node: HTMLDivElement) {
    const scroller = node.closest("main");
    if (!scroller) return;
    const mode = grid ? "grid" : "list";
    const saved = offsets[mode];
    const focusId = offsets.focusId;
    offsets.focusId = null;
    let entering = true;
    let disposed = false;
    let frame = 0;
    function columnCount() {
      const tracks = getComputedStyle(node).gridTemplateColumns;
      return tracks === "none" ? 1 : tracks.split(" ").length;
    }
    function toolbarInset() {
      return parseFloat(getComputedStyle(node).getPropertyValue("--catalog-inset")) || 0;
    }
    function update() {
      frame = 0;
      const first = node.firstElementChild;
      if (!first || !scroller) return;
      const columns = columnCount();
      // The first card may be far off screen during a jump or a mode change.
      // Chromium rounds even DOMRect.height there at fractional DPI. Use its
      // layout height, independent of screen position, to size both spacers.
      const pitch = parseFloat(getComputedStyle(first).height) + parseFloat(getComputedStyle(node).rowGap);
      if (!Number.isFinite(pitch) || pitch <= 0) return;
      const height = scroller.clientHeight;
      const top = scroller.getBoundingClientRect().top + scroller.clientTop - node.getBoundingClientRect().top;
      const origin = scroller.scrollTop - top - toolbarInset();
      const layout = { columns, pitch, origin };
      const reflow = !viewport || viewport.columns !== columns || viewport.pitch !== pitch;
      const anchor = grid && offsets.grid && (entering || reflow) ? offsets.anchor : undefined;
      const position = anchor ? gridScroll(layout, anchor) : entering && saved ? saved : scroller.scrollTop;
      const offset = top + position - scroller.scrollTop;
      if (!viewport || reflow || viewport.height !== height ||
          Math.floor(viewport.offset / pitch) !== Math.floor(offset / pitch)) {
        viewport = { columns, pitch, height, offset };
      }
      const restore = anchor || (entering && (saved || focusId !== null));
      const focus = entering ? focusId : null;
      entering = false;
      if (restore) {
        // Mount the destination rows and spacers before scrollTop is clamped.
        void tick().then(() => {
          if (disposed || !scroller) return;
          scroller.scrollTop = position;
          offsets[mode] = scroller.scrollTop;
          if (grid && !anchor) offsets.anchor = gridAnchor(layout, scroller.scrollTop, games.length);
          if (focus !== null && document.activeElement === document.body) {
            node.querySelector<HTMLButtonElement>(`[data-game-id="${focus}"]`)?.focus({ preventScroll: true });
          }
          schedule();
        });
      } else if (position !== offsets[mode]) {
        offsets[mode] = position;
        if (grid) offsets.anchor = gridAnchor(layout, position, games.length);
      }
    }
    function schedule() {
      if (!frame) frame = requestAnimationFrame(update);
    }
    async function move(event: KeyboardEvent) {
      const source = event.target;
      if (!scroller || !(source instanceof HTMLButtonElement) || !source.hasAttribute("data-game-id") ||
          event.defaultPrevented || event.isComposing || event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
      const index = Number(source.parentElement?.getAttribute("aria-posinset")) - 1;
      if (!viewport && range.end < games.length) {
        cancelAnimationFrame(frame);
        update();
      }
      const columns = columnCount();
      const height = scroller.clientHeight - toolbarInset();
      const pageRows = viewport ? Math.max(1, Math.floor(height / viewport.pitch)) : 1;
      const target = catalogTarget(event.key, index, games.length, columns, pageRows);
      if (target === null) return;
      event.preventDefault();
      if (target === index) return;
      const id = games[target].id;
      if (viewport && (target < range.start || target >= range.end)) {
        // A distant destination has no DOM element until its rows are mounted.
        viewport = { ...viewport, columns, offset: Math.floor(target / columns) * viewport.pitch };
        await tick();
      }
      if (disposed || games[target]?.id !== id) return;
      const button = node.querySelector<HTMLButtonElement>(`[data-game-id="${id}"]`);
      button?.focus({ preventScroll: true });
      button?.scrollIntoView({ block: "nearest", inline: "nearest" });
    }
    if (saved || focusId !== null) untrack(update);
    else if (offsets[grid ? "list" : "grid"]) scroller.scrollTop = 0;
    const observer = new ResizeObserver(schedule);
    observer.observe(node);
    observer.observe(scroller);
    if (node.parentElement) observer.observe(node.parentElement);
    scroller.addEventListener("scroll", schedule, { passive: true });
    node.addEventListener("keydown", move);
    schedule();
    return () => {
      disposed = true;
      observer.disconnect();
      scroller.removeEventListener("scroll", schedule);
      node.removeEventListener("keydown", move);
      cancelAnimationFrame(frame);
    };
  }
</script>

{#if !grid}
  <div class="catalog-columns" aria-hidden="true">
    <div class="column-labels">
      <div class="cover-slot"></div>
      <div class="entry" data-column="entry">{tr("Название")}</div>
      <div class="status" data-column="status">{tr("Статус")}</div>
      <div class="playtime" data-column="playtime">{tr("Время")}</div>
      <div class="last-played" data-column="last-played">{tr("Последний запуск")}</div>
      <div class="rating" data-column="rating" title={tr("Рейтинг VNDB")}>VNDB</div>
      <div class="rating" data-column="personal" title={tr("Моя оценка")}>{tr("Моя")}</div>
    </div>
  </div>
{/if}

<div
  role="list"
  class={{ shelf: grid, rows: !grid }}
  style:--cover-width={width + "px"}
  style:padding-top={range.before + "px"}
  style:padding-bottom={range.after + "px"}
  {@attach measure}
>
  {#each items as item, i (item.id)}
    {@render card(item, range.start + i)}
  {/each}
</div>

<style>
  div {
    overflow-anchor: none;
  }
  .rows {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    row-gap: 7px;
    margin-block: 7px;
  }
</style>
