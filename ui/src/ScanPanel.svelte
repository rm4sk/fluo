<script lang="ts">
  import { tr } from "./i18n.svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { onMount, tick } from "svelte";
  import RelocateLibrary from "./RelocateLibrary.svelte";
  import {
    FolderPlus,
    Folder,
    FolderMinus,
    X,
    Search,
    Check,
    ChevronLeft,
    ChevronRight,
    RotateCw,
    TriangleAlert,
    Square,
  } from "@lucide/svelte";
  import {
    reviewCount,
    scanRanges,
    initialChoices,
    ready,
    selected,
    bulk,
    type ScanOptions,
    type ScanPlan,
    type Review,
  } from "./scan";

  let {
    playing,
    detectSteam,
    onapplied,
    onrelocated,
    showLibrary,
    showGame,
    onschedule,
    takeReview,
  }: {
    playing: boolean;
    detectSteam: boolean;
    onapplied: () => Promise<void>;
    onrelocated: () => Promise<void>;
    showLibrary: () => void;
    showGame: (id: number) => void;
    onschedule: (options: ScanOptions) => void;
    takeReview: () => Review | null;
  } = $props();
  const labels = $derived({
    add: tr("Новая игра"),
    move: tr("Папка перемещена"),
    missing: tr("Папка не найдена"),
    returned: tr("Папка снова доступна"),
  });
  let options = $state<ScanOptions>({ roots: [], excluded: [], depth: 3, startup: false, minutes: 0 });
  let plan = $state.raw<ScanPlan | null>(null);
  let page = $state(0);
  const ranges = $derived(scanRanges(plan?.rows.length ?? 0));
  const range = $derived(ranges[page]);
  const visible = $derived(
    plan && range
      ? plan.rows.slice(range.start, range.end).map((row, offset) => ({ row, i: range.start + offset }))
      : [],
  );
  let results = $state<HTMLDivElement>();
  let barHeight = $state(0);
  let choices = $state<ReturnType<typeof initialChoices>>([]);
  let picks = $derived(plan ? selected(plan.rows, choices) : []);
  let pending = $state<"options" | "find" | "apply" | "">("");
  let locked = $derived(!!pending || playing);
  let scheduleLocked = $derived(locked || !options.roots.length);
  let online = $state(false);
  let relocating = $state(false);
  let issue = $state("");
  let notice = $state("");
  let id = "";
  let disposed = false;

  async function run(kind: "options" | "find" | "apply", action: () => Promise<void>) {
    if (pending) return;
    pending = kind;
    issue = "";
    notice = "";
    try {
      await action();
    } catch (error) {
      issue = String(error);
    } finally {
      pending = "";
    }
  }
  async function showPage(index: number) {
    if (!ranges[index] || index === page) return;
    page = index;
    await tick();
    results?.scrollIntoView({ behavior: "instant", block: "start" });
  }
  async function discard() {
    const job = id;
    id = "";
    page = 0;
    plan = null;
    choices = [];
    if (job) await invoke("cancel_scan", { id: job });
  }
  function change(command: string, data: Record<string, unknown> = {}) {
    void run("options", async () => {
      const updated = await invoke<ScanOptions | null>(command, data);
      if (updated) {
        options = updated;
        onschedule(options);
        if (command !== "set_schedule") await discard();
      }
    });
  }
  function search() {
    if (!options.roots.length) return;
    void run("find", async () => {
      await discard();
      if (disposed) return;
      const job = crypto.randomUUID();
      id = job;
      const found = await invoke<ScanPlan | null>("scan_library", { id: job, online: detectSteam && online, automatic: false });
      if (!found || job !== id || disposed) {
        notice = tr("Поиск остановлен");
        return;
      }
      plan = found;
      choices = initialChoices(found.rows);
    });
  }
  function keepGame(game: number) {
    void run("options", async () => {
      const current = plan;
      if (!current) return;
      await invoke("keep_steam_game", { id, game });
      if (disposed || current !== plan) return;
      const review = current.steam.review.filter((entry) => entry.game !== game);
      plan = { ...current, steam: { ...current.steam, review } };
    });
  }
  function apply() {
    void run("apply", async () => {
      const count = await invoke<number>("apply_scan", { id, choices: picks });
      id = "";
      page = 0;
      choices = [];
      plan = null;
      await onapplied();
      notice = tr("Изменений в библиотеке —") + " " + count;
    });
  }
  function stop() {
    void discard().catch((error) => (issue = String(error)));
  }
  onMount(() => {
    const review = takeReview();
    if (review) {
      id = review.id;
      plan = review.plan;
      choices = initialChoices(review.plan.rows);
    }
    void run("options", async () => {
      options = await invoke<ScanOptions>("scan_options");
    });
    return () => {
      disposed = true;
      if (pending !== "apply") stop();
    };
  });
</script>

<svelte:window
  onkeydown={(event) => {
    if (event.key === "F5") {
      event.preventDefault();
      if (!event.repeat && !plan && !relocating) search();
    }
  }}
/>
<div class="bar heading">
  <h1>{tr("Поиск игр")}</h1>
  {#if pending === "find"}
    <button class="primary" onclick={stop}><Square />{tr("Остановить")}</button>
  {:else}
    <button class="primary" disabled={!options.roots.length || !!pending} onclick={search}>
      {#if plan}<RotateCw />{tr("Повторить поиск")}{:else}<Search />{tr("Найти игры")}{/if}
    </button>
  {/if}
</div>
<p>{tr("Выберите папки, в которых хранятся игры. Перед сохранением можно проверить список и файлы запуска.")}</p>
<div class="panel source">
  {#each [false, true] as exclude (exclude)}
    <div class="bar line">
      <h3>{exclude ? tr("Исключения") : tr("Папки с играми")}</h3>
      <button onclick={() => change("pick_folders", { exclude })} disabled={locked}>
        {#if exclude}<FolderMinus />{tr("Исключить папку")}{:else}<FolderPlus />{tr("Добавить папку")}{/if}
      </button>
    </div>
    {#each exclude ? options.excluded : options.roots as path, i (path)}
      <div class="line path">
        <Folder />
        <div>{path}</div>
        <button
          aria-label={(tr("Убрать из списка") + " ") + path}
          title={tr("Убрать из списка")}
          disabled={locked}
          onclick={() => change("remove_folder", { index: i, exclude })}><X /></button
        >
      </div>
    {/each}
  {/each}
  <div class="bar line">
    {tr("Глубина поиска внутри игры")}
    <div class="steps" role="group" aria-label={tr("Глубина поиска внутри игры")}>
      {#each [1, 2, 3, 4, 5, 6, 7, 8] as n (n)}
        <button
          aria-pressed={options.depth === n}
          disabled={locked}
          class={{ active: options.depth === n }}
          onclick={() => {
            if (n !== options.depth) change("set_depth", { depth: n });
          }}>{n}</button
        >
      {/each}
    </div>
  </div>
  <div class="schedule">
    <label
      ><input
        type="checkbox"
        checked={options.startup}
        disabled={scheduleLocked}
        onchange={(e) =>
          change("set_schedule", { startup: e.currentTarget.checked, minutes: options.minutes })}
      />{tr("Искать игры при запуске Fluo")}</label
    >
    <div class="steps" role="group" aria-label={tr("Интервал поиска")}>
      {#each [0, 5, 15, 30, 60] as n (n)}
        <button
          aria-pressed={options.minutes === n}
          disabled={scheduleLocked}
          class={{ active: options.minutes === n }}
          title={n === 0 ? tr("Выключить таймер") : (tr("Повторять поиск каждые") + " ") + n + (" " + tr("мин"))}
          onclick={() => {
            if (n !== options.minutes) change("set_schedule", { startup: options.startup, minutes: n });
          }}
        >
          {n === 0 ? tr("Без таймера") : n + (" " + tr("мин"))}
        </button>
      {/each}
    </div>
  </div>
  {#if detectSteam}
    <div class="steam">
      <label
        ><input type="checkbox" disabled={!!pending} bind:checked={online} />{tr("Проверять новые игры Steam через VNDB")}</label
      >
      <p>
        {tr("При ручном поиске Fluo отправит в VNDB только номера Steam AppID, для которых нет сохранённого ответа.")}
      </p>
    </div>
  {/if}
</div>

{#if playing}<p>{tr("Чтобы изменить папки или применить результаты, завершите игру.")}</p>{/if}
<RelocateLibrary bind:open={relocating} disabled={locked || !!plan} {options}
  applied={async (next) => {
    options = next;
    onschedule(options);
    issue = notice = "";
    await onrelocated();
  }} />
{#if issue}<div class="alert" role="alert">{issue}</div>{/if}
{#if pending === "find"}
  <div class="row message" role="status"><Search />{tr("Проверяем папки и выбираем файлы запуска…")}</div>
{:else if notice}
  <div class="row message" role="status">
    <Check />{notice}
    <button onclick={showLibrary}>{tr("В библиотеку")}<ChevronRight /></button>
  </div>
{/if}
{#if plan}
  <div class="bar summary">
    <h2>{reviewCount(plan) ? tr("Результаты поиска") : tr("Новых изменений нет")}</h2>
    <div>{tr("Проверено папок —")} {plan.checked} {tr("· В библиотеке —")} {plan.known}</div>
  </div>
  {#if plan.steam.unverified}
    <p role="status">
      {plan.steam.failed ? tr("Не удалось подключиться к VNDB.") : tr("Сетевая проверка выключена.")}
      {tr("Осталось проверить игр Steam —")} {plan.steam.unverified}{tr(". Повторите поиск с проверкой через VNDB.")}
    </p>
  {/if}
  {#if plan.steam.skipped}<p>{tr("Игр Steam без совпадений в VNDB —")} {plan.steam.skipped}.</p>{/if}
  {#if plan.steam.review.length}
    <section class="panel steam-review">
      <h3>{tr("Проверьте записи Steam")}</h3>
      <p>{tr("Здесь есть папки Steam или игры без совпадений в VNDB. Откройте карточку, чтобы проверить запись. Если оставить её, Fluo больше не предложит проверку.")}</p>
      {#each plan.steam.review as entry (entry.game)}
        <div class="row">
          <strong>{entry.title}</strong>
          <button disabled={!!pending} onclick={() => showGame(entry.game)}>{tr("Карточка игры")}</button>
          <button disabled={locked} onclick={() => keepGame(entry.game)}>{tr("Оставить в библиотеке")}</button>
        </div>
      {/each}
    </section>
  {/if}
  {#if plan.cache_failed}<p>
      {tr("Не удалось сохранить ответы VNDB. При следующем поиске они понадобятся повторно.")}
    </p>{/if}
  {#if plan.unreadable.length}
    <details class="panel warning">
      <summary>{tr("Не удалось прочитать папки (")}{plan.unreadable.length})</summary>
      {#each plan.unreadable as path, i (i)}<div>{path}</div>{/each}
    </details>
  {/if}
  {#if plan.rows.length}
    <p>
      {tr("Для спорных совпадений выберите .exe вручную. Отметка о пропавшей папке сохранит игру и её историю.")}
    </p>
    <div class="bar actions" bind:clientHeight={barHeight}>
      {#if ranges.length > 1}
        <div class="page-row">
          <div class="pager">
            <button
              aria-label={tr("Предыдущая страница")}
              disabled={page === 0 || !!pending}
              onclick={() => showPage(page - 1)}><ChevronLeft /></button
            >
            <select
              aria-label={tr("Диапазон результатов")}
              value={page}
              disabled={!!pending}
              onchange={(event) => showPage(Number(event.currentTarget.value))}
            >
              {#each ranges as part, index (part.start)}
                <option value={index}>{part.start + 1}–{part.end} / {plan.rows.length}</option>
              {/each}
            </select>
            <button
              aria-label={tr("Следующая страница")}
              disabled={page + 1 === ranges.length || !!pending}
              onclick={() => showPage(page + 1)}><ChevronRight /></button
            >
          </div>
          <span>{tr("Групповой выбор и применение действуют на все страницы.")}</span>
        </div>
      {/if}
      <button
        disabled={!!pending}
        onclick={() => {
          if (plan) choices = bulk(plan.rows, choices, true);
        }}>{tr("Выбрать доступные")}</button
      >
      <button
        disabled={!!pending}
        onclick={() => {
          if (plan) choices = bulk(plan.rows, choices, false);
        }}>{tr("Снять выбор")}</button
      >
      <button class="primary" disabled={!picks.length || playing || !!pending} onclick={apply}>
        <Check />{pending === "apply" ? tr("Сохранение…") : tr("Применить (") + picks.length + ")"}
      </button>
    </div>
    <div class="panel results" bind:this={results} style:scroll-margin-top="{barHeight + 8}px">
      {#each visible as { row, i } (i)}
        <div class={["result", { chosen: choices[i].checked }]}>
          <div class="choice">
            <label>
              <input
                type="checkbox"
                aria-label={(tr("Выбрать") + " ") + row.title}
                bind:checked={choices[i].checked}
                disabled={!ready(row, choices[i]) || !!pending}
              />
              <strong>{row.title}</strong>
            </label>
            <div class="meta">
              {labels[row.action]}{row.engine ? " · " + row.engine : ""}{row.steam_id
                ? " · Steam " + row.steam_id
                : ""}
            </div>
            {#if row.previous}<div class="old">{row.previous}</div>{/if}
            <div>{row.folder}</div>
          </div>
          {#if row.candidates.length}
            <div class="executables">
              <select
                aria-label={(tr("Файл запуска") + " ") + row.title}
                value={choices[i].exe ?? -1}
                disabled={!!pending}
                onchange={(event) => {
                  choices[i].exe = Number(event.currentTarget.value);
                  choices[i].checked = true;
                }}
              >
                {#if row.suggested === null}<option disabled value={-1}>{tr("Выберите .exe")}</option>{/if}
                {#each row.candidates as candidate, j (candidate.relative)}
                  <option value={j}>{candidate.relative}</option>
                {/each}
              </select>
              {#if choices[i].exe !== null}
                <div>{row.candidates[choices[i].exe].reasons.join(" · ")}</div>
              {:else}
                <div class="attention"><TriangleAlert />{tr("Нужен выбор файла")}</div>
              {/if}
            </div>
          {/if}
        </div>
      {/each}
    </div>
  {/if}
{/if}

<style>
  .steam-review .row {
    border-top: 1px solid var(--line);
    padding-block: 10px;
    flex-wrap: wrap;
  }
  .steam-review strong {
    flex: 1 1 170px;
    overflow-wrap: anywhere;
  }
  .steam {
    border-top: 1px solid var(--line);
    margin-top: 7px;
    padding: 12px 0 2px;
  }
  .schedule {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
    margin-top: 12px;
  }
  .schedule label,
  .steam label {
    display: flex;
    align-items: center;
    gap: 9px;
    cursor: pointer;
  }
  .steam p {
    font-size: 13px;
    margin: 6px 0 0 26px;
  }

  .heading,
  .line,
  .summary {
    justify-content: space-between;
  }
  .heading h1,
  .line h3,
  .summary h2,
  .bar.line {
    margin: 0;
  }
  .line {
    min-height: 44px;
  }
  .path {
    display: flex;
    align-items: center;
    gap: 12px;
    color: var(--sub);
    overflow-wrap: anywhere;
  }
  .path div {
    flex: 1;
  }
  .source {
    margin-bottom: 18px;
    padding: 12px 20px;
  }
  .line + .bar.line {
    border-top: 1px solid var(--line);
    margin-top: 7px;
    padding-top: 7px;
  }
  .line button {
    color: var(--accent);
  }
  .steps {
    display: flex;
    gap: 2px;
    padding: 3px;
    border-radius: 9px;
    background: var(--input);
  }
  .source .steps button {
    min-width: 31px;
    justify-content: center;
    padding: 6px 8px;
    color: var(--sub);
    font-size: 13px;
    border-radius: 6px;
  }
  .source .steps button.active {
    color: var(--text);
    background: var(--soft);
  }
  .summary {
    margin-top: 24px;
    color: var(--sub);
  }
  .message {
    color: var(--accent);
  }
  .message button,
  .actions .primary {
    margin-left: auto;
  }
  .actions {
    position: sticky;
    top: 0;
    padding: 10px 0;
    background: var(--bg);
    z-index: 1;
    gap: 4px;
  }
  .page-row,
  .pager {
    display: flex;
    align-items: center;
  }
  .page-row {
    flex-basis: 100%;
    gap: 12px;
    font-size: 13px;
    color: var(--sub);
    padding-bottom: 4px;
  }
  .pager {
    flex: none;
    gap: 2px;
    background: var(--input);
    border-radius: 9px;
  }
  .pager select {
    border: 0;
    padding-inline: 5px;
    font-variant-numeric: tabular-nums;
    cursor: pointer;
  }
  .pager button {
    padding: 8px;
  }
  .warning {
    margin-bottom: 12px;
    overflow-wrap: anywhere;
    color: var(--sub);
  }
  summary {
    cursor: pointer;
    color: var(--text);
  }
  .results {
    overflow: hidden;
    padding: 0;
  }
  .result {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 16px;
    padding: 16px 18px;
    font-size: 13px;
    color: var(--sub);
    overflow-wrap: anywhere;
  }
  .result + .result {
    border-top: 1px solid var(--line);
  }
  .chosen {
    background: color-mix(in srgb, var(--accent) 5%, transparent);
  }
  .choice {
    flex: 1 1 235px;
    min-width: 0;
  }
  .choice label,
  .attention {
    display: flex;
    align-items: center;
    gap: 9px;
  }
  .choice label {
    cursor: pointer;
    color: var(--text);
    font-size: 15px;
  }
  input {
    width: 17px;
    height: 17px;
    margin: 0;
    flex-shrink: 0;
  }
  .choice div {
    margin-left: 26px;
  }
  .meta {
    color: var(--accent);
    margin-top: 4px;
  }
  .old {
    text-decoration: line-through;
  }
  .executables {
    flex: 0 1 290px;
    min-width: 0;
  }
  .executables select {
    width: 100%;
    margin-bottom: 5px;
  }
  .attention {
    color: var(--warning);
  }
</style>
