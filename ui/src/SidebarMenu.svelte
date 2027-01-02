<script lang="ts" module>
  export type SidebarTarget = {
    x: number;
    y: number;
    key?: string;
    collection?: { id: number; name: string };
  };
</script>

<script lang="ts">
  import { tr } from "./i18n.svelte";
  import { tick } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { ArrowLeft, Settings, Pencil, EyeOff, RotateCcw, Trash2, X } from "@lucide/svelte";
  import type { Options } from "./catalog";
  import { categoryVisible } from "./catalog";

  let {
    target,
    items,
    options,
    selected,
    refresh,
    close,
  }: {
    target: SidebarTarget;
    items: { key: string; title: string; count: number }[];
    options: Options;
    selected: string;
    refresh: () => Promise<void>;
    close: () => void;
  } = $props();
  let dialog: HTMLDialogElement;
  let section = $state<"main" | "categories" | "rename" | "delete">("main");
  let name = $state("");
  let category = $derived(items.find((i) => i.key === target.key));
  let all = $derived(section === "categories" || (!category && !target.collection));
  let busy = $state(false);
  let issue = $state("");

  function place() {
    const rect = dialog.getBoundingClientRect();
    dialog.style.left = Math.max(10, Math.min(target.x, window.innerWidth - rect.width - 10)) + "px";
    dialog.style.top = Math.max(10, Math.min(target.y, window.innerHeight - rect.height - 10)) + "px";
  }
  function attachMenu(node: HTMLDialogElement) {
    dialog = node;
    node.showModal();
    place();
  }
  async function show(next: typeof section) {
    name = target.collection?.name ?? "";
    section = next;
    issue = "";
    await tick();
    if (!dialog?.open) return;
    place();
    if (section === "rename") {
      const input = dialog.querySelector("input");
      input?.focus();
      input?.select();
    } else dialog.querySelector("button")?.focus({ preventScroll: true });
  }
  async function save(command: string, data: Record<string, unknown>, stay = false) {
    if (busy) return;
    issue = "";
    busy = true;
    try {
      await invoke(command, data);
      await refresh();
      if (!stay) dialog.close();
    } catch (error) {
      issue = String(error);
    } finally {
      busy = false;
    }
  }
  function setCategory(key?: string, value?: boolean) {
    const categories = { ...options.categories };
    if (key === undefined) {
      for (const row of items) delete categories[row.key];
    } else if (value === undefined) delete categories[key];
    else categories[key] = value;
    void save("library_options", { options: { ...options, categories } }, all);
  }
</script>

<svelte:window onresize={place} />
<dialog {@attach attachMenu} aria-label={tr("Настройка боковой панели")} closedby="any" onclose={close}>
  <div class="top">
    {#if section !== "main"}<button aria-label={tr("Назад к меню")} onclick={() => show("main")}
        ><ArrowLeft /></button
      >{/if}
    <strong>{all ? tr("Категории") : (category?.title ?? target.collection?.name)}</strong>
    <button aria-label={tr("Закрыть меню")} onclick={() => dialog.close()}><X /></button>
  </div>
  {#if all}
    <div class="list">
      {#each items as item (item.key)}
        <label>
          <input
            type="checkbox"
            disabled={busy}
            aria-label={item.title}
            checked={categoryVisible(item.key, item.count, selected, options.categories)}
            onchange={(e) => setCategory(item.key, e.currentTarget.checked)}
          />
          {item.title}
          <small
            >{options.categories[item.key] === true
              ? tr("всегда")
              : options.categories[item.key] === false
                ? tr("скрыта")
                : item.count
                  ? ""
                  : tr("пусто")}</small
          >
        </label>
      {/each}
    </div>
    <button class="reset" disabled={busy} onclick={() => setCategory()}
      ><RotateCcw />{tr("Автоматически скрывать пустые")}</button
    >
  {:else if category}
    <button disabled={busy} onclick={() => setCategory(category?.key, false)}
      ><EyeOff />{tr("Скрыть категорию")}</button
    >
    <label>
      <input
        type="checkbox"
        checked={options.categories[category.key] === true}
        disabled={busy}
        onchange={(e) => setCategory(category?.key, e.currentTarget.checked ? true : undefined)}
      />
      {tr("Показывать, даже если пусто")}
    </label>
    <button onclick={() => show("categories")}><Settings />{tr("Настроить категории")}</button>
  {:else if target.collection}
    {#if section === "rename"}
      <form
        onsubmit={(e) => {
          e.preventDefault();
          if (name.trim() && target.collection)
            void save("rename_collection", { collection: target.collection.id, name: name.trim() });
        }}
      >
        <input bind:value={name} placeholder={tr("Новое название")} aria-label={tr("Новое название")} required />
        <button class="primary" disabled={busy || !name.trim()}>{tr("Сохранить")}</button>
      </form>
    {:else if section === "delete"}
      <p>
        {tr("Удалить коллекцию «")}{target.collection.name}{tr("»? Игры и история запусков останутся в библиотеке.")}
      </p>
      <button onclick={() => dialog.close()}>{tr("Отмена")}</button>
      <button
        class="danger"
        disabled={busy}
        onclick={() => save("delete_collection", { collection: target.collection?.id })}
        ><Trash2 />{tr("Удалить коллекцию")}</button
      >
    {:else}
      <button onclick={() => show("rename")}><Pencil />{tr("Переименовать коллекцию")}</button>
      <button class="danger" onclick={() => show("delete")}><Trash2 />{tr("Удалить коллекцию…")}</button>
    {/if}
  {/if}
  {#if issue}<p role="alert">{issue}</p>{/if}
</dialog>

<style>
  dialog {
    position: fixed;
    inset: auto;
    margin: 0;
    width: 312px;
    max-height: calc(100vh - 20px);
    overflow: auto;
    background: var(--panel);
    color: var(--text);
    border: 1px solid var(--line);
    border-radius: 12px;
    padding: 7px;
    box-shadow: 0 10px 38px #0003;
    scrollbar-width: thin;
  }
  dialog::backdrop {
    background: transparent;
  }
  .top,
  label {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .top {
    padding: 0 0 5px 8px;
  }
  strong {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  button,
  label {
    width: 100%;
    text-align: left;
    padding: 7px 10px;
    overflow-wrap: anywhere;
    line-height: 1.35;
    font-size: 13px;
    border-radius: 8px;
  }
  label {
    cursor: pointer;
    color: var(--sub);
  }
  label:hover {
    background: var(--hover);
    color: var(--text);
  }
  label input {
    margin: 0;
    width: 16px;
    height: 16px;
    flex-shrink: 0;
  }
  small {
    margin-left: auto;
    color: var(--muted);
  }
  .top button,
  form button {
    width: auto;
    padding: 6px;
  }
  button :global(svg) {
    flex: none;
    width: 16px;
    height: 16px;
  }
  .reset {
    margin-top: 5px;
    color: var(--accent);
  }
  .list {
    padding: 4px 0;
    border-block: 1px solid var(--line);
  }
  form,
  p {
    margin: 8px;
    font-size: 13px;
    overflow-wrap: anywhere;
  }
  p[role="alert"],
  .danger {
    color: color-mix(in srgb, #e64250 70%, var(--text));
  }
</style>
