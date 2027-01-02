<script lang="ts">
  import { tr, locale } from "./i18n.svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { onDestroy, onMount } from "svelte";
  import { X, Search, RefreshCw, Download, Mic2, ExternalLink } from "@lucide/svelte";
  import { type Cast, groupCast, groupTags, facts, traits, initials } from "./characters";
  import TranslatedDescription from "./TranslatedDescription.svelte";
  let { game, vn, page, hideSpoilers }: {
    game: number;
    vn: string;
    page: "people" | "tags";
    hideSpoilers: boolean;
  } = $props();
  let query = $state("");
  let spoilers = $state(false);
  let data = $state.raw<Cast>();
  let selected = $state("");
  let token = $state("");
  let loading = $state(false);
  let opening = $state(false);
  let error = $state("");
  let version = 0;

  const groups = $derived(groupCast(data?.people ?? [], query));
  const tagGroups = $derived(groupTags(data?.tags ?? []));
  const person = $derived(
    groups.flatMap((g) => g.entries).find((p) => p.id === selected) ?? groups[0]?.entries[0],
  );
  const hidden = $derived(page === "people" ? data?.hidden : data?.hiddenTags);
  onMount(() => {
    spoilers = !hideSpoilers;
    void read(false);
  });
  async function read(online: boolean) {
    if (loading) return;
    const seq = ++version;
    if (online) token = crypto.randomUUID();
    loading = true;
    error = "";
    try {
      const result = await invoke<Cast>("vn_cast", { game, vn, spoilers, token: token || null });
      if (seq === version) data = result;
    } catch (e) {
      if (seq === version) error = String(e);
    } finally {
      if (seq === version) {
        loading = false;
        token = "";
      }
    }
  }
  async function openEntry(entry: string | null) {
    if (!entry || loading || opening) return;
    const seq = version;
    opening = true;
    error = "";
    try {
      await invoke("open_vn_entry", { game, vn, entry, spoilers });
    } catch (e) {
      if (seq === version) error = tr(String(e));
    } finally {
      opening = false;
    }
  }
  function stop() {
    ++version;
    if (token) void invoke("cancel_vn", { token }).catch(() => {});
    token = "";
    loading = false;
  }
  function toggle() {
    if (loading) return;
    spoilers = !spoilers;
    data = undefined;
    query = "";
    selected = "";
    void read(false);
  }
  onDestroy(stop);
</script>

<div class="toolbar">
  {#if page === "people"}
    <h3>{tr("Персонажи")} {data?.cached ? "(" + data.people.length + ")" : ""}</h3>
  {:else}
    <h3>{tr("Теги VNDB")} {data ? "(" + data.tags.length + ")" : ""}</h3>
  {/if}
  <label class="toggle">
    {tr("Показывать спойлеры")}
    <input type="checkbox" role="switch" checked={spoilers} disabled={loading} onchange={toggle} />
  </label>
</div>
{#if error}<div class="alert" role="alert">{error}</div>{/if}
{#if loading && !token}<p role="status">{tr("Открываем сохранённые данные…")}</p>
{:else if data}
  {#if page === "people"}
    <div class="tools">
      {#if data.cached}
        <label class="find"
          ><Search />
          <input
            aria-label={tr("Найти персонажа")}
            placeholder={tr("Имя или актёр озвучки")}
            type="search"
            bind:value={query}
          />
        </label>
      {:else}
        <p>
          {tr("Fluo запросит персонажей и актёров озвучки по номеру")} {vn}{tr(". Список сохранится в библиотеке.")}
        </p>
      {/if}
      {#if token}<button onclick={stop}><X />{tr("Отменить загрузку")}</button>
      {:else}<button class="load" onclick={() => read(true)}>
          {#if data.cached}<RefreshCw />{tr("Обновить персонажей")}{:else}<Download />{tr("Загрузить персонажей из VNDB")}{/if}
        </button>{/if}
    </div>
    {#if token}<small role="status">{tr("Загружаем данные из VNDB…")}</small>
    {:else if data.cached && !data.current}<small
        >{tr("Обновите список для загрузки актёров озвучки.")}</small
      >{/if}
  {/if}
  {#if !spoilers && hidden}<small class="hidden">{tr("Скрыто из-за спойлеров —")} {hidden}</small>{/if}
  {#if page === "tags"}
    <div class="tags">
      {#each tagGroups as group (group.title)}
        <h3>{tr(group.title)}</h3>
        <div class="pills">
          {#each group.entries as t (t)}
            {#snippet label()}
              {t.name}{t.spoiler ? " ⚠" : ""}
              <small>{t.rating.toLocaleString(locale.language, { maximumFractionDigits: 1 })}</small>
            {/snippet}
            {#if t.id}
              <button class="pill" title={tr("Открыть на VNDB")} disabled={opening || loading}
                onclick={() => openEntry(t.id)}>{@render label()}<ExternalLink /></button>
            {:else}
              <span class="pill">{@render label()}</span>
            {/if}
          {/each}
        </div>
      {:else}
        <p>{tr("Нет доступных тегов.")}</p>
      {/each}
    </div>
  {:else if data.cached}
    {#if person}
      <div class="split">
        <div class="cast" role="group" aria-label={tr("Список персонажей")}>
          {#each groups as group (group.title)}
            <h3>{tr(group.title)}</h3>
            {#each group.entries as p (p.id)}
              <button
                class={{ active: p.id === person.id }}
                aria-pressed={person.id === p.id}
                onclick={() => (selected = p.id)}
              >
                <b aria-hidden="true">{initials(p.name)}</b>{p.name}{p.spoiler ? " ⚠" : ""}
              </button>
            {/each}
          {/each}
        </div>
        {#key person.id}
          <article aria-label={tr("О персонаже")}>
            <div class="top">
              <h2>{person.name}</h2>
              <button class="entry" disabled={opening || loading} onclick={() => openEntry(person.id)}>
                <ExternalLink />{tr("Открыть на VNDB")}
              </button>
            </div>
            {#if person.original && person.original !== person.name}<small>{person.original}</small
              >{/if}
            {#if person.spoiler}<small class="hidden"
                >{person.spoiler === 2 ? tr("Сильный спойлер") : tr("Спойлер")}</small
              >{/if}
            {#each person.voices as voice (voice)}
              <div class="voice">
                <Mic2 />{voice.name}{voice.original && voice.original !== voice.name
                  ? " · " + voice.original
                  : ""}{voice.note ? " · " + voice.note : ""}
              </div>
            {/each}
            {#if person.description}
              {#key person.description}
                <TranslatedDescription
                  {game}
                  {vn}
                  character={person.id}
                  text={person.description}
                  {spoilers}
                />
              {/key}
            {/if}
            <dl>
              {#each [...facts(person, tr, locale.language), ...traits(person.traits, tr)] as [key, value], i (key + i)}
                <dt>{key}</dt>
                <dd>{value}</dd>
              {/each}
            </dl>
          </article>
        {/key}
      </div>
    {:else}
      <p>{query ? tr("Никого не нашли. Попробуйте другое имя.") : tr("Нет доступных персонажей.")}</p>
    {/if}
  {/if}
{/if}

<style>
  .toolbar,
  .tools,
  .find,
  .pills,
  .voice,
  .pill {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }
  .tools {
    justify-content: space-between;
  }
  h3 {
    margin: 18px 0 8px;
    color: var(--sub);
  }
  .toolbar h3 {
    margin: 0;
  }
  .toolbar {
    margin-bottom: 12px;
    border-bottom: 1px solid var(--line);
    padding-bottom: 14px;
  }
  .toggle {
    border: 0;
    margin: 0 0 0 auto;
    padding: 0;
  }
  .tools {
    margin: 14px 0;
  }
  .tools p {
    flex: 1 1 270px;
    margin: 0;
  }
  .find {
    flex-wrap: nowrap;
    background: var(--input);
    border: 1px solid var(--line);
    border-radius: 8px;
    padding-left: 10px;
    color: var(--sub);
    flex: 1 1 230px;
    max-width: 350px;
  }
  .find input {
    border: 0;
    background: transparent;
    width: 100%;
    padding-left: 0;
    color: var(--text);
  }
  .hidden {
    display: block;
    color: var(--accent);
    margin: 8px 0;
  }
  .load,
  .pill {
    background: var(--soft);
    color: var(--accent);
  }
  .tags {
    overflow-wrap: anywhere;
  }
  .pill {
    border-radius: 8px;
    padding: 5px 10px;
    overflow-wrap: anywhere;
    font-size: 13px;
  }
  .entry {
    color: var(--accent);
    font-size: 13px;
  }
  .pill :global(svg) {
    width: 13px;
    height: 13px;
  }
  button.pill:hover:not(:disabled) {
    border-color: var(--accent);
  }
  .split {
    display: grid;
    grid-template-columns: minmax(155px, 30%) minmax(0, 1fr);
    gap: 18px;
    border-top: 1px solid var(--line);
    margin-top: 14px;
  }
  .cast,
  article {
    overflow: auto;
    max-height: calc(87dvh - 230px);
    scrollbar-width: thin;
    overflow-wrap: anywhere;
  }
  .cast {
    padding-right: 8px;
  }
  .cast button {
    width: 100%;
    text-align: left;
  }
  .cast b {
    color: var(--accent);
    background: var(--soft);
    font-size: 12px;
    border-radius: 9px;
    min-width: 32px;
    height: 32px;
    display: grid;
    place-items: center;
  }
  article {
    border-left: 1px solid var(--line);
    padding: 16px 10px 0 18px;
  }
  .voice {
    margin-top: 10px;
    color: var(--sub);
    font-size: 13px;
  }
  dl {
    display: grid;
    grid-template-columns: minmax(90px, 30%) minmax(0, 1fr);
    gap: 8px 12px;
  }
  dt {
    color: var(--sub);
  }
  dd {
    margin: 0;
  }
</style>
