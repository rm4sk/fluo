<script lang="ts">
  import { Ellipsis, ExternalLink, EyeOff, FolderSearch, Gamepad2, Play, Search, Settings, Star } from "@lucide/svelte";
  import Artwork from "./Artwork.svelte";
  import { byGroup, hasSteamApp, type Game } from "./catalog";
  import { tr, locale } from "./i18n.svelte";
  import { duration, gridTime, lastPlayed } from "./locale";

  let { game, status, grid, blur, star, now, playing, busy, steamAvailable, open, action, menu, drag, endDrag }: {
    game: Game;
    status: string;
    grid: boolean;
    blur: boolean;
    star: string;
    now: number;
    playing: boolean;
    busy: boolean;
    steamAvailable: boolean;
    open: (keyboard: boolean) => void;
    action: (type: "play" | "launch" | "relocate" | "link" | "steam" | "vndb") => void;
    menu: (event: MouseEvent) => void;
    drag: () => void;
    endDrag: () => void;
  } = $props();

  const missing = $derived(!playing && game.missing);
  const chooseExe = $derived(!playing && !missing && !game.exe);
  const label = $derived(playing ? tr("Перейти к игре") : missing ? tr("Укажите новую папку игры")
    : chooseExe ? tr("Указать файл запуска") : tr("Играть"));
  const state = $derived(playing ? tr("Запущена") : missing ? tr("Папка не найдена") : status);
  const time = $derived(duration(locale.language, game.total_seconds));
  const subtitle = $derived([game.metadata.developers[0], game.metadata.released?.slice(0, 4)]
    .filter(Boolean).join(" · "));

  function score(value: number | null, digits: number) {
    return value == null ? "—" : value.toLocaleString(locale.language, {
      minimumFractionDigits: digits, maximumFractionDigits: digits,
    });
  }
</script>

<button
  class={grid ? "tile" : "row game-row"}
  draggable="true"
  ondragstart={(event) => {
    if (!event.dataTransfer) return;
    event.dataTransfer.setData("application/x-fluo-game", String(game.id));
    event.dataTransfer.effectAllowed = "copy";
    drag();
  }}
  ondragend={endDrag}
  oncontextmenu={menu}
  data-game-id={game.id}
  onclick={(event) => open(event.detail === 0)}
  aria-label={[game.hidden && tr("Скрытая игра"), game.title, state, time].filter(Boolean).join(" ")}
  title={game.title}
>
  <Artwork {game} {blur} small={!grid} />
  <div class="entry">
    <div class="title-line">
      {#if game.hidden}<EyeOff />{/if}
      <strong>{game.title}</strong>
      {#if game.favorite}<Star fill={star} stroke={star} />{/if}
    </div>
    {#if grid}
      <div class="details">
        <span class={{ playing, missing }} title={state}>{state}</span>
        <span title={time}>{gridTime(locale.language, game.total_seconds)}</span>
      </div>
    {:else if subtitle}
      <div class="subtitle" title={subtitle}>{subtitle}</div>
    {/if}
  </div>
  {#if !grid}
    <div class={["status", { playing, missing }]} title={state}>{state}</div>
    <div class="playtime" title={time}>{time}</div>
    <div class="last-played" title={tr("Последний запуск")}>{game.last_played
      ? lastPlayed(locale.language, game.last_played, now) : "—"}</div>
    <div class="rating" title={tr("Рейтинг VNDB")}>{score(game.metadata.rating == null
      ? null : game.metadata.rating / 10, 2)}</div>
    <div class="rating personal" style:color={star} title={tr("Моя оценка")}>{score(game.rating, 1)}</div>
  {/if}
</button>
<div class={grid ? "cover-tools" : "row-tools"}>
  <button
    class="quick-play primary"
    title={label}
    aria-label={label + " · " + game.title}
    disabled={missing && busy}
    onclick={() => action(missing ? "relocate" : chooseExe ? "launch" : "play")}
  >
    {#if missing}<FolderSearch />{:else if chooseExe}<Settings />{:else}<Play fill="currentColor" />{/if}
  </button>
  {#if grid && hasSteamApp(game)}
    <button class="steam-link" disabled={!steamAvailable}
      title={steamAvailable ? tr("Открыть в Steam") : tr("Клиент Steam не найден")}
      aria-label={tr("Открыть в Steam") + " · " + game.title}
      onclick={() => action("steam")}><Gamepad2 /></button>
  {/if}
  {#if grid && game.vndb_id}
    <button title={tr("Открыть на VNDB")} aria-label={tr("Открыть на VNDB") + " · " + game.title}
      onclick={() => action("vndb")}><ExternalLink /></button>
  {:else if grid && byGroup(game, "review", now)}
    <button title={tr("Проверить VNDB")} aria-label={tr("Проверить VNDB") + " · " + game.title}
      onclick={() => action("link")}><Search /></button>
  {/if}
</div>
<button
  class="more"
  title={tr("Действия с игрой")}
  aria-label={tr("Действия с игрой") + " " + game.title}
  onclick={menu}><Ellipsis /></button
>

<style>
  .subtitle, .status, .playtime, .last-played, .rating {
    font-size: 12px;
    color: var(--sub);
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .missing {
    color: var(--text);
    font-weight: 600;
  }
  .playing {
    color: var(--accent);
    font-weight: 600;
  }
  .row-tools, .cover-tools {
    position: absolute;
    display: flex;
  }
  .row-tools {
    right: 51px;
    top: 50%;
    transform: translateY(-50%);
  }
  .cover-tools {
    inset: 0 0 auto;
    aspect-ratio: 1/1.42;
    align-items: flex-end;
    padding: 8px;
    gap: 4px;
    pointer-events: none;
    opacity: 0;
  }
  :global(.motion) .cover-tools {
    transition: opacity .16s;
  }
  :global(.card-wrap:hover) .cover-tools,
  :global(.card-wrap:focus-within) .cover-tools {
    opacity: 1;
  }
  @media (hover: none) {
    .cover-tools { opacity: 1; }
  }
  .cover-tools button, .row-tools button {
    pointer-events: auto;
    width: 32px;
    height: 32px;
    border-radius: 50%;
    padding: 0;
    justify-content: center;
  }
  .cover-tools button:not(.primary) {
    background: var(--panel);
    border-color: var(--line);
    color: var(--text);
  }
  .cover-tools button:not(.primary):hover {
    color: var(--accent);
  }
</style>
