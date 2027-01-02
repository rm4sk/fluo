<script lang="ts">
  import { tr, locale } from "./i18n.svelte";
  import { invoke } from "@tauri-apps/api/core";
  import {
    ChartNoAxesCombined,
    Clock3,
    LibraryBig,
    Star,
    Check,
    Settings,
    RefreshCw,
    ChevronRight,
  } from "@lucide/svelte";
  import { monthSeries, type StatsOptions, type Summary, type Series } from "./activity";
  import type { Game } from "./catalog";
  import DiskUsage from "./DiskUsage.svelte";
  import ActivityChart from "./ActivityChart.svelte";

  let {
    games,
    prefs,
    statuses,
    format,
    select,
    settings,
    refresh,
  }: {
    games: Game[];
    prefs: StatsOptions;
    statuses: string[];
    format: (seconds: number) => string;
    select: (game: Game) => void;
    settings: () => void;
    refresh: () => void;
  } = $props();

  // App remounts this view after a snapshot change. A late reply goes to the old view only.
  const report = invoke<Summary>("statistics");
  const number = $derived(new Intl.NumberFormat(locale.language));
  const days = $derived.by(() => {
    const weekday = new Intl.DateTimeFormat(locale.language, { weekday: "short", timeZone: "UTC" });
    return Array.from({ length: 7 }, (_, i) => weekday.format(Date.UTC(2024, 0, i + 1)));
  });
  const colors = ["muted", "secondary", "warning", "accent", "danger", "sub"];
  const now = new Date();
  let byId = $derived(new Map(games.map((game) => [game.id, game])));
  function weekdaySeries(seconds: number[]): Series {
    return seconds.map((value, i) => [days[i], value]);
  }
  function ring(counts: number[], total: number) {
    let edge = 0;
    const stops = counts.map((count, i) => {
      const start = edge;
      edge += (count * 100) / total;
      return `var(--${colors[i]}) ${start}% ${edge}%`;
    });
    return `conic-gradient(${stops.join(",")},var(--line) ${edge}% 100%)`;
  }
</script>

<div class="intro">
  <div>
    <h1>{tr("Статистика")}</h1>
    <p>
      {prefs.include_hidden ? tr("Включая скрытые игры") : tr("Без скрытых игр")} {tr("· Обновлено")} {now.toLocaleTimeString(
        locale.language,
        { hour: "2-digit", minute: "2-digit" },
      )}
    </p>
  </div>
  <div class="actions">
    <button onclick={refresh} aria-label={tr("Обновить статистику")} title={tr("Обновить статистику")}
      ><RefreshCw /></button
    >
    <button onclick={settings}><Settings />{tr("Настройки статистики")}</button>
  </div>
</div>

{#await report}
  <p role="status">{tr("Подсчёт статистики…")}</p>
{:then summary}
  {#if !summary.games}
    <div class="panel empty">
      <ChartNoAxesCombined />
      <h2>{games.length ? tr("Все игры скрыты") : tr("В библиотеке ещё нет игр")}</h2>
      <p>
        {games.length
          ? tr("В настройках статистики можно включить скрытые игры.")
          : tr("После добавления игр здесь появится сводка библиотеки.")}
      </p>
    </div>
  {:else}
    <div class="overview">
      <div class="panel">
        <span><LibraryBig />{tr("В библиотеке")}</span><strong>{number.format(summary.games)}</strong><small
          >{tr("Запускались ·")} {number.format(summary.played)}</small
        >
      </div>
      <div class="panel">
        <span><Clock3 />{tr("Время в играх")}</span><strong>{format(summary.seconds)}</strong><small
          >{tr("На игру ·")} {summary.played ? format(Math.floor(summary.seconds / summary.played)) : "—"}</small
        >
      </div>
      <div class="panel">
        <span><Check />{tr("Пройдено")}</span><strong>{number.format(summary.by_status[3])}</strong><small
          >{Math.round((summary.by_status[3] * 100) / summary.games)}{tr("% библиотеки")}</small
        >
      </div>
      <div class="panel">
        <span><Star />{tr("Средняя оценка")}</span><strong
          >{summary.average_rating?.toLocaleString(locale.language, { minimumFractionDigits: 1 }) ?? "—"}</strong
        ><small>{tr("Оценок ·")} {number.format(summary.rated)}</small>
      </div>
    </div>
    <div class="details panel">
      <div>{tr("Сессий")}<strong>{number.format(summary.activity.count)}</strong></div>
      <div>{tr("Средняя сессия")}<strong>{summary.activity.count ? format(summary.activity.average_seconds) : "—"}</strong></div>
      <div>{tr("Связано с VNDB")}<strong>{number.format(summary.linked)}</strong></div>
      <div>{tr("Скриншотов")}<strong>{number.format(summary.screenshots)}</strong></div>
      {#if summary.activity.chars}
        <div>{tr("Символов")}<strong>{number.format(summary.activity.chars)}</strong></div>
        <div>{tr("Строк")}<strong>{number.format(summary.activity.lines)}</strong></div>
        <div>{tr("Символов в час")}<strong>{summary.activity.speed ? number.format(summary.activity.speed) : "—"}</strong></div>
      {/if}
    </div>
    <div class="charts">
      {#if summary.activity.count}
        <ActivityChart title={tr("По месяцам")} rows={monthSeries(summary.activity, locale.language)} value={format} timeline />
        <ActivityChart title={tr("По дням недели")} rows={weekdaySeries(summary.activity.weekdays)} value={format} timeline secondary />
      {:else}
        <p class="hint">{tr("После первой игровой сессии здесь появятся графики активности.")}</p>
      {/if}
      <div class="panel">
        <h2>{tr("Статусы")}</h2>
        <div class="status">
          <div class="ring" aria-hidden="true" style:background={ring(summary.by_status, summary.games)}>
            <b>{number.format(summary.games)}</b>
          </div>
          <div class="legend">
            {#each statuses as label, i (label)}
              <div>
                <i style:background={"var(--" + colors[i] + ")"}></i>{label}<b
                  >{number.format(summary.by_status[i])}</b
                >
              </div>
            {/each}
          </div>
        </div>
      </div>
      <div class="panel">
        <h2>{tr("Время по играм")}</h2>
        <div class="top-games">
          {#each summary.top_games as [id, seconds] (id)}
            {#if byId.has(id)}
              <button class="game" onclick={() => select(byId.get(id)!)} title={byId.get(id)?.title}>
                <span>{byId.get(id)?.title}</span>
                <small>{format(seconds)}</small><ChevronRight />
                <i style:width={(seconds / summary.top_games[0][1]) * 100 + "%"}></i>
              </button>
            {/if}
          {:else}
            <p>{tr("Пока нет запусков.")}</p>
          {/each}
        </div>
      </div>
      <ActivityChart title={tr("Популярные жанры")} rows={summary.genres} />
      <ActivityChart title={tr("Время по жанрам")} rows={summary.genre_seconds} value={format} secondary />
      <ActivityChart title={tr("Разработчики")} rows={summary.developers} secondary />
      <ActivityChart title={tr("Теги VNDB")} rows={summary.tags} />
      <ActivityChart
        title={tr("Мои оценки")}
        rows={summary.ratings.map((n, i) => [String(i + 1), n])}
        timeline
      />
      <ActivityChart title={tr("Годы выхода")} rows={Object.entries(summary.years)} secondary />
    </div>
    <DiskUsage />
  {/if}
{:catch reason}
  <div class="alert" role="alert">{tr("Не удалось подсчитать статистику.")} {String(reason)}</div>
{/await}

<style>
  .intro,
  .actions,
  .status,
  .game,
  .legend div {
    display: flex;
    align-items: center;
  }
  .intro {
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
    margin-bottom: 20px;
  }
  .intro h1 {
    margin-bottom: 2px;
  }
  .intro p {
    margin: 0;
    font-size: 13px;
  }
  .actions {
    gap: 4px;
    flex-wrap: wrap;
  }
  .actions button {
    border-color: var(--line);
    background: var(--panel);
  }
  .overview,
  .charts,
  .details {
    display: grid;
    gap: 12px;
    font-variant-numeric: tabular-nums;
  }
  .overview {
    grid-template-columns: repeat(4, minmax(0, 1fr));
  }
  .overview .panel {
    min-width: 0;
    padding: 16px;
  }
  .overview span {
    margin: 0;
    gap: 7px;
    font-size: 13px;
  }
  .overview :global(svg),
  .empty :global(svg) {
    color: var(--accent);
  }
  .overview strong {
    display: block;
    font-size: clamp(20px, 2vw, 26px);
    font-weight: 600;
    letter-spacing: -0.4px;
    margin: 6px 0 2px;
  }
  .details {
    margin: 12px 0;
    grid-template-columns: repeat(auto-fit, minmax(106px, 1fr));
    font-size: 12px;
    color: var(--sub);
    padding: 16px;
  }
  .details strong {
    display: block;
    font-size: 16px;
    font-weight: 600;
    color: var(--text);
    margin-top: 3px;
  }
  .charts {
    grid-template-columns: repeat(2, minmax(0, 1fr));
    align-items: stretch;
  }
  .charts .panel h2 {
    margin: 0 0 14px;
    font-size: 16px;
  }
  .hint {
    grid-column: 1/-1;
    margin: 8px 0;
  }
  .status {
    gap: 24px;
    min-height: 216px;
    flex-wrap: wrap;
    justify-content: center;
  }
  .ring {
    display: grid;
    place-items: center;
    aspect-ratio: 1;
    width: clamp(114px, 12vw, 146px);
    border-radius: 50%;
  }
  .ring b {
    display: grid;
    place-items: center;
    width: 78%;
    aspect-ratio: 1;
    background: var(--panel);
    border-radius: 50%;
    font-weight: 600;
    font-size: 21px;
  }
  .legend {
    flex: 1;
    min-width: 176px;
    color: var(--sub);
    font-size: 13px;
  }
  .legend div {
    gap: 8px;
    line-height: 2.2;
  }
  .legend i {
    width: 8px;
    height: 8px;
    border-radius: 50%;
  }
  .legend b {
    margin-left: auto;
    font-weight: 500;
    color: var(--text);
  }
  .top-games {
    max-height: 222px;
    overflow-y: auto;
    scrollbar-width: thin;
    padding: 3px 6px 3px 3px;
  }
  .game {
    position: relative;
    width: 100%;
    padding: 8px 4px;
    font-size: 13px;
    gap: 6px;
  }
  .game span {
    margin-left: 0;
    display: block;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--text);
  }
  .game small {
    margin-left: auto;
    white-space: nowrap;
  }
  .game i {
    position: absolute;
    height: 2px;
    background: var(--secondary);
    bottom: 0;
    left: 0;
    border-radius: 1px;
  }
  .empty {
    display: grid;
    justify-items: center;
    text-align: center;
    padding: 56px 16px;
  }
  .empty :global(svg) {
    width: 40px;
    height: 40px;
  }
  @media (max-width: 1060px) {
    .overview {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
  }
  @media (max-width: 960px) {
    .charts {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>
