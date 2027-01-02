<script lang="ts">
  import { tr, locale, setLanguage } from "./i18n.svelte";
  import { editedGames, editorTarget, nextEditor, type NoteDraft } from "./unsaved";
  import { languages, gameCount, duration, lastPlayed, libraryLabels, type LibraryProfile } from "./locale";
  import {
    type PlayEvent,
    type SteamClient,
    type Tick,
    defaults,
    type Tracking,
    type Tools,
    modes,
    sessionRate,
    gameReading,
    startedStatus,
  } from "./playback";
  import { readingStatus, type Reading } from "./reading";
  import MetadataSettings from "./MetadataSettings.svelte";
  import SessionHistory from "./SessionHistory.svelte";
  import CatalogCard from "./CatalogCard.svelte";
  import CatalogWindow from "./CatalogWindow.svelte";
  import WindowPicker from "./WindowPicker.svelte";
  import SteamGridKey from "./SteamGridKey.svelte";
  import DraftConflicts from "./DraftConflicts.svelte";
  import DiscordSettings from "./DiscordSettings.svelte";
  import AccountSettings from "./AccountSettings.svelte";
  import { type Mode, type Progress, type VndbPrefs, type VndbStatus, queueLabel } from "./maintenance";
  import ReadingSettings from "./ReadingSettings.svelte";
  import TranslationSettings from "./TranslationSettings.svelte";
  import TrackingSettings from "./TrackingSettings.svelte";
  import LaunchEditor from "./LaunchEditor.svelte";
  import Characters from "./Characters.svelte";
  import VndbPane from "./VndbPane.svelte";
  import Gallery from "./Gallery.svelte";
  import { releases } from "./releases.svelte";
  import AboutPanel from "./AboutPanel.svelte";
  import DiskUsage from "./DiskUsage.svelte";
  import { clearSizes } from "./disk";
  import WindowSettings from "./WindowSettings.svelte";
  import ScalingSettings from "./ScalingSettings.svelte";
  import { status as scaleStatus, type ScaleEvent } from "./scaling";
  import type { StatsOptions } from "./activity";
  import StatsSettings from "./StatsSettings.svelte";
  import Activity from "./Activity.svelte";
  import Artwork from "./Artwork.svelte";
  import ArtPicker from "./ArtPicker.svelte";
  import type { ArtKind } from "./art";
  import { reviewCount, type Review, type ScanOptions, type ScanPlan } from "./scan";
  import ScanPanel from "./ScanPanel.svelte";
  import GameFolder from "./GameFolder.svelte";
  import SidebarMenu, { type SidebarTarget } from "./SidebarMenu.svelte";
  import GameMenu, { type GameAction } from "./GameMenu.svelte";
  import FilterPanel from "./FilterPanel.svelte";
  import { facets, emptyFilters, retainAvailable, filterLibrary, compileFilters } from "./filters";
  import BackupPanel from "./BackupPanel.svelte";
  import { BackupChecks, type BackupRun } from "./backup-schedule";
  import { initial, navigate, step, keyDirection, sessionScope, sessionRequest, type Direction, type Place, type SessionScope } from "./navigation";
  import { onMount, tick as rendered } from "svelte";
  import type { CatalogOffsets } from "./catalogWindow";
  import { on } from "svelte/events";
  import { SvelteMap } from "svelte/reactivity";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { invoke, Channel } from "@tauri-apps/api/core";
  import {
    LibraryBig,
    Keyboard,
    Layers,
    Scaling,
    Camera,
    Languages,
    Globe,
    ChartNoAxesCombined,
    Search,
    Plus,
    Settings,
    Star,
    Dice5,
    ArrowLeft,
    ArrowRight,
    ArrowUp,
    ArrowDown,
    FolderX,
    FolderSearch,
    SlidersHorizontal,
    Ellipsis,
    RefreshCw,
    CircleHelp,
    Info,
    Pause,
    LogOut,
    Timer,
    Play,
    Folder,
    FolderOpen,
    Clock3,
    Palette,
    UserRound,
    MessageCircle,
    Archive,
    Check,
    BookOpen,
    Heart,
    X,
    Save,
    Undo2,
    Gamepad2,
    LayoutGrid,
    List,
    ImagePlus,
    Image as ImageIcon,
    ChevronRight,
    Minus,
    Square,
    Copy,
  } from "@lucide/svelte";
  import themes from "./themes.json";
  import logo from "../../Fluo.App/Assets/fluo.png";
  import "./style.css";

  import {
    type Game,
    type CatalogRow,
    completeCatalog,
    type Options,
    type Sort,
    sorts,
    byGroup,
    categoryVisible,
    selectGames,
    lotteryPool,
    gameEdit,
    editPayload,
    mergeDraft,
    draftConflicts,
    type DraftKey,
    hasChanges,
    hasSteamApp,
  } from "./catalog";
  type Session = {
    id: number;
    game_id: number;
    start: string;
    end: string | null;
    seconds: number;
    chars_read: number;
    lines_read: number;
    state: number;
  };
  type Library<Row = Game> = {
    games: Row[];
    sessions: Session[];
    collections: { id: number; name: string; games: number[] }[];
  };
  type Snapshot = {
    profile: LibraryProfile;
    resumable: number[];
    options: Options;
    stats: StatsOptions;
    tracking: Tracking;
    reader: Reading;
    reading_enabled: boolean;
    tools: Tools;
    library: Library<CatalogRow>;
    appearance: { language: string; font: "System" | "GoogleSans"; theme: string; animations: boolean | null };
  };
  const statuses = $derived([tr("Не начата"), tr("Прохожу"), tr("Приостановлена"), tr("Пройдена"), tr("Отложена"), tr("Брошена")]);
  let profile = $state<LibraryProfile>();
  const profileLabels = $derived(libraryLabels(locale.language, profile));
  let steamAvailable = $state(true);
  // Each response replaces the whole library. Editable fields live in drafts.
  let library = $state.raw<Library>({ games: [], sessions: [], collections: [] });
  let statsPrefs = $state<StatsOptions>({ months: 12, top_genres: 10, include_hidden: false });
  let reader = $state<Reading>();
  let readingEnabled = $state(false);
  let tools = $state<Tools>({ emulator: "", remulator: "", ntleas: "", ja_args: "", ru_args: "" });
  let tracking = $state<Tracking>({ ...defaults });
  const settingsPages = $derived([
    ["appearance", tr("Внешний вид"), Palette],
    ["library", tr("Библиотека"), LibraryBig],
    ["vndb", "VNDB", Globe],
    ["account", tr("Аккаунт VNDB"), UserRound],
    ["translation", tr("Перевод описаний"), Languages],
    ["launch", tr("Запуск игр"), Play],
    ["time", tr("Учёт времени"), Clock3],
    ["discord", "Discord", MessageCircle],
    ["shots", tr("Скриншоты"), Camera],
    ["overlay", tr("Оверлей"), Layers],
    ["scaling", tr("Масштабирование"), Scaling],
    ["keys", tr("Горячие клавиши"), Keyboard],
    ["backup", tr("Резервное копирование"), Archive],
    ["stats", tr("Статистика"), ChartNoAxesCombined],
    ["about", tr("Данные и о программе"), Info],
  ] as const);
  type SettingsPage = (typeof settingsPages)[number][0];
  let settingsTab = $state<SettingsPage>("appearance");
  function openSettingsPage(key: SettingsPage) {
    if (key === "vndb") showQueue();
    else settingsTab = key;
    content.scrollTop = 0;
  }
  let options = $state<Options>({
    sort: "Title",
    descending: false,
    show_hidden: false,
    categories: {},
    split_filters: true,
    show_ero_tags: false,
    hide_spoiler_tags: true,
    detect_steam: true,
    compact: false,
    grid: true,
    width: 180,
    blur: true,
  });
  const categories = $derived([
    ["all", tr("Все игры"), LibraryBig],
    ["fav", tr("Избранное"), Heart],
    ["recent", tr("Недавно запущенные"), Clock3],
    ["added", tr("Недавно добавленные"), Plus],
    ["s0", tr("Не начатые"), Timer],
    ["s1", tr("Прохожу"), Play],
    ["s2", tr("Приостановленные"), Pause],
    ["s3", tr("Пройденные"), Check],
    ["s4", tr("Отложенные"), BookOpen],
    ["s5", tr("Брошенные"), LogOut],
    ["steam", "Steam VN", Gamepad2],
    ["review", tr("Требуют проверки VNDB"), CircleHelp],
    ["missing", tr("Папка не найдена"), FolderX],
  ] as const);
  let history = $state.raw(initial());
  let page = $derived(history.current.page);
  const detailTabs = $derived([
    ["description", tr("Описание")],
    ["info", tr("Информация")],
    ["people", tr("Персонажи")],
    ["genres", tr("Жанры")],
    ["tags", tr("Теги VNDB")],
    ["screenshots", tr("Скриншоты")],
    ["sessions", tr("История сессий")],
  ] as const);
  type DetailTab = (typeof detailTabs)[number][0];
  let detailTab = $state<DetailTab>("description");
  async function linkFromDetail() {
    const id = item?.id;
    detailTab = "description";
    await rendered();
    if (item?.id === id && page === "detail") currentVn?.open();
  }
  function navigateDetail(event: KeyboardEvent, index: number) {
    if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey || event.isComposing) return;
    const count = detailTabs.length;
    switch (event.key) {
      case "ArrowRight": index = (index + 1) % count; break;
      case "ArrowLeft": index = (index + count - 1) % count; break;
      case "Home": index = 0; break;
      case "End": index = count - 1; break;
      default: return;
    }
    event.preventDefault();
    detailTab = detailTabs[index][0];
    document.getElementById("detail-tab-" + detailTab)?.focus();
  }
  let error = $state("");
  let shortcutName = $state("");
  let query = $state("");
  let searchInput: HTMLInputElement;
  let content: HTMLElement;
  let group = $state("all");
  let collection = $state("");
  let collectionQuery = $state("");
  let changingMembership = $state(false);
  let adding = $state(false);
  let themeId = $state("Dark");
  let appFont = $state<"System" | "GoogleSans">("System");
  let motion = $state<boolean | null>(null);
  const preference = window.matchMedia("(prefers-reduced-motion: reduce)");
  let reduced = $state(preference.matches);
  let theme = $derived(themes.find((t) => t.id === themeId) ?? themes[3]);
  let item = $derived(library.games.find((g) => g.id === history.current.id));
  let memberships = $derived.by(() => {
    const id = item?.id;
    return id == null ? [] : library.collections.filter((c) => c.games.includes(id));
  });
  let collectionChoices = $derived.by(() => {
    const q = collectionQuery.trim().toLowerCase();
    return q ? library.collections.filter((c) => c.name.toLowerCase().includes(q)) : library.collections;
  });
  let games = $derived(library.games.filter((g) => options.show_hidden || !g.hidden));
  let visibleIds = $derived(new Set(games.map((g) => g.id)));
  let now = $state(Date.now());
  let counts = $derived(categories.map(([key]) => games.filter((g) => byGroup(g, key, now)).length));
  let selectedCollection = $derived(library.collections.find((c) => group === "c" + c.id));
  let catalogTitle = $derived(selectedCollection?.name ?? categories.find((c) => c[0] === group)?.[1] ?? tr("Все игры"));
  let pendingWidth = $state<number | null>(null);
  let coverWidth = $derived(pendingWidth ?? options.width);
  let filters = $state(emptyFilters());
  const offsets: CatalogOffsets = { grid: 0, list: 0, focusId: null };
  let lastSignature = "";
  const signature = $derived(JSON.stringify([
    group, query.trim().toLocaleLowerCase(), filters, options.sort, options.descending, options.show_hidden,
  ]));
  // Reset even when no games match and the catalog is temporarily unmounted.
  $effect.pre(() => {
    if (signature === lastSignature) return;
    offsets.grid = offsets.list = 0;
    offsets.anchor = undefined;
    offsets.focusId = null;
    if (lastSignature && page === "library") content.scrollTop = 0;
    lastSignature = signature;
  });
  let filtersOpen = $state(false);
  let choices = $derived(facets(games));
  let applied = $derived(compileFilters(filters));
  let matches = $derived(filterLibrary(games, applied));
  let filtered = $derived(
    selectGames(matches, group, query, options, selectedCollection?.games ?? [], now),
  );
  let lottery = $derived(lotteryPool(page, games, filtered));
  let fixedOrder = $derived(group === "recent" || group === "added");
  let running = $state<number[]>([]);
  let draft = $state(gameEdit());
  let sidebarMenu = $state<SidebarTarget | null>(null);
  const categoryRows = $derived(
    categories.map(([key, title], i) => ({ key, title, count: counts[i] })).slice(1),
  );
  function openSidebarMenu(e: MouseEvent, target: Omit<SidebarTarget, "x" | "y">) {
    e.preventDefault();
    const box = (e.currentTarget as HTMLElement).getBoundingClientRect();
    sidebarMenu = { x: e.clientX || box.right, y: e.clientY || box.bottom, ...target };
  }
  let menu = $state<{ x: number; y: number; id: number } | null>(null);
  let folderPicker = $state.raw<{ game: Game | null } | null>(null);
  let menuGame = $derived(library.games.find((g) => g.id === menu?.id));
  let dragging = $state<number | null>(null);
  let dropTarget = $state<number | null>(null);
  function openMenu(e: MouseEvent, game: Game) {
    e.preventDefault();
    const box = (e.currentTarget as HTMLElement).getBoundingClientRect();
    menu = { id: game.id, x: e.clientX || box.left, y: e.clientY || box.top };
  }
  function gameAction(game: number, action: GameAction) {
    menu = null;
    switch (action.type) {
      case "details":
        visit({ page: "detail", id: game });
        break;
      case "play":
        if (running.includes(game)) windowAction(game, "RestoreGame");
        else play(game);
        break;
      case "shortcut":
        shortcutName = "";
        void attempt(async () => {
          shortcutName = await invoke<string>("create_game_shortcut", { game });
        });
        break;
      case "relocate": {
        const target = library.games.find((row) => row.id === game);
        if (target && !running.length) folderPicker = { game: target };
        break;
      }
      case "steam":
      case "folder":
      case "vndb": {
        const command = { folder: "open_game_folder", vndb: "open_game_vndb", steam: "open_game_steam" }[action.type];
        void attempt(() => invoke(command, { game }));
        break;
      }
      case "launch":
      case "link":
      case "refresh":
        visit({ page: "detail", id: game });
        if (action.type !== "launch") detailTab = "description";
        void attempt(async () => {
          await rendered();
          if (item?.id !== game || page !== "detail") return;
          if (action.type === "launch") await currentLaunch?.open();
          else if (action.type === "link") currentVn?.open();
          else currentVn?.refreshEntry();
        });
        break;
      case "cover":
      case "banner":
        setArt(game, action.type);
        break;
      case "create":
        void execute("create_collection", { name: action.name, game });
        break;
      case "collection":
        void execute("membership", { collection: action.id, game, add: action.add });
        break;
      case "change":
        void attempt(async () => {
          await invoke("change_game", { game, change: action.change });
          const unsaved = drafts.get(game);
          if (unsaved) drafts.set(game, { ...unsaved, ...action.change });
          await refresh();
        });
        break;
      case "remove":
        void attempt(async () => {
          const warning = await invoke<string | null>("remove_entry", {
            game, exclude: action.exclude, mediaFolder: action.mediaFolder, olderStamp: action.olderStamp,
          });
          drafts.delete(game);
          notes.delete(game);
          conflicts.delete(game);
          takeReview();
          await refresh();
          if (warning) error = warning;
        });
        break;
    }
  }
  function stopDrag() {
    dragging = null;
    dropTarget = null;
  }
  function dropGame(e: DragEvent, collection: number) {
    e.preventDefault();
    const game = dragging;
    stopDrag();
    if (game !== null && e.dataTransfer?.getData("application/x-fluo-game") === String(game)) {
      void execute("membership", { collection, game, add: true });
    }
  }
  const appWindow = getCurrentWindow();
  let maximized = $state(false);
  const windowSize = () =>
    attempt(async () => {
      maximized = await appWindow.isMaximized();
    });
  let ready = $state(false);
  const format = (seconds: number) => duration(locale.language, seconds);
  let savingChoice = $state(false);
  async function changeChoice(select: HTMLSelectElement, field: "font" | "language") {
    if (savingChoice) return;
    savingChoice = true;
    try {
      if (field === "font") await execute("set_font", { font: select.value });
      else await execute("set_language", { language: select.value });
    } finally {
      select.value = field === "font" ? appFont : locale.language;
      savingChoice = false;
    }
  }
  const conflicts = new SvelteMap<number, DraftKey[]>();
  let pendingFields = $derived(item ? conflicts.get(item.id) ?? [] : []);
  function resolveField(key: DraftKey, useSaved: boolean) {
    if (!item) return;
    if (useSaved) draft = { ...draft, [key]: gameEdit(item)[key] };
    conflicts.set(item.id, pendingFields.filter((field) => field !== key));
  }
  let refreshStarted = 0;
  let refreshApplied = 0;
  let loadedSessions = $state<SessionScope>("none");
  let sessionLoadFailed = $state(false);
  async function refresh() {
    await refreshSnapshot();
  }
  async function refreshSnapshot(saved?: { id: number; submitted: typeof draft }) {
    const revision = ++refreshStarted;
    const scope = sessionScope(history.current);
    sessionLoadFailed = false;
    let snapshot: Snapshot;
    try {
      snapshot = await invoke<Snapshot>("snapshot", { scope: sessionRequest(scope) });
    } catch (reason) {
      if (revision !== refreshStarted || scope !== sessionScope(history.current)) return;
      sessionLoadFailed = true;
      throw reason;
    }
    if (revision < refreshApplied) return;
    const currentScope = sessionScope(history.current);
    if (scope !== currentScope && currentScope !== "none") return;
    if (scope !== currentScope) snapshot.library.sessions = [];
    completeCatalog(snapshot.library);
    refreshApplied = revision;
    if (item || drafts.size) {
      const previous = new Map(library.games.map((game) => [game.id, game]));
      for (const game of snapshot.library.games) {
        const old = previous.get(game.id);
        const active = item?.id === game.id;
        const mine = active ? draft : drafts.get(game.id);
        if (!old || !mine) continue;
        const before = saved?.id === game.id ? saved.submitted : gameEdit(old);
        const updated = gameEdit(game);
        const pending = draftConflicts(mine, before, updated, conflicts.get(game.id));
        if (pending.length) conflicts.set(game.id, pending);
        else conflicts.delete(game.id);
        const next = mergeDraft(mine, before, updated);
        if (active) draft = next;
        else if (hasChanges(game, next)) drafts.set(game.id, next);
        else drafts.delete(game.id);
      }
    }
    if (notes.size || drafts.size) {
      const bindings = new Map(snapshot.library.games.map((game) => [game.id, game.vndb_id]));
      for (const [id, note] of notes) if (bindings.get(id) !== note.vn) notes.delete(id);
      for (const id of drafts.keys()) {
        if (!bindings.has(id)) {
          drafts.delete(id);
          conflicts.delete(id);
        }
      }
    }
    profile = snapshot.profile;
    loadedSessions = currentScope;
    library = snapshot.library;
    options = snapshot.options;
    statsPrefs = snapshot.stats;
    tracking = snapshot.tracking;
    tools = snapshot.tools;
    reader = snapshot.reader;
    readingEnabled = snapshot.reading_enabled;
    if (
      (group.startsWith("c") && !selectedCollection) ||
      (group !== "all" && options.categories[group] === false)
    )
      group = "all";
    filters = retainAvailable(filters, choices);
    now = Date.now();
    setLanguage(snapshot.appearance.language);
    themeId = snapshot.appearance.theme;
    appFont = snapshot.appearance.font;
    motion = snapshot.appearance.animations;
    if (!ready) {
      for (const id of snapshot.resumable ?? []) play(id, true);
    }
    ready = true;
  }
  async function attempt(fn: () => Promise<void>) {
    error = "";
    try {
      await fn();
    } catch (reason) {
      error = String(reason);
    }
  }
  let review = $state.raw<Review | null>(null);
  let searching = "";
  let timer: number | undefined;
  let backupRun = $state<BackupRun>();
  const backups = new BackupChecks(
    () => invoke<BackupRun>("check_scheduled_backup"),
    (result) => {
      backupRun = result;
      if (result.error) error = tr("Не удалось создать автоматическую копию.") + " " + result.error;
    },
  );

  function takeReview() {
    const report = review;
    review = null;
    if (searching) {
      const id = searching;
      searching = "";
      void invoke("cancel_scan", { id }).catch(() => {});
    }
    return report;
  }

  async function checkFolders() {
    if (searching || review || page === "scan" || running.length) return;
    const id = crypto.randomUUID();
    searching = id;
    try {
      const plan = await invoke<ScanPlan | null>("scan_library", { id, online: false, automatic: true });
      if (searching !== id) return;
      if (plan && reviewCount(plan)) review = { id, plan };
      else await invoke("cancel_scan", { id });
    } catch (reason) {
      if (searching === id) error = String(reason);
    } finally {
      if (searching === id) searching = "";
    }
  }

  let metadataStatus = $state<VndbStatus>();
  let queueProgress = $state<Progress | null>(null);
  let queueToken = $state("");
  let currentVn = $state.raw<ReturnType<typeof VndbPane>>();
  let currentLaunch = $state.raw<ReturnType<typeof LaunchEditor>>();
  let queueAgain = false;
  const queueText = $derived(queueLabel(queueProgress, !!queueToken, tr));

  async function loadMetadata() {
    metadataStatus = await invoke<VndbStatus>("vndb_status");
  }
  async function saveMetadata(prefs: VndbPrefs) {
    metadataStatus = await invoke<VndbStatus>("set_vndb", { prefs });
  }
  function showQueue() {
    settingsTab = "vndb";
    if (page !== "settings") visit({ page: "settings" });
    void attempt(loadMetadata);
  }
  async function discardQueue() {
    await attempt(async () => {
      await invoke("stop_vndb_queue", { token: null });
      queueProgress = null;
      await loadMetadata();
    });
  }
  async function cancelQueue() {
    if (!queueToken) return;
    queueAgain = false;
    await attempt(async () => {
      await invoke("stop_vndb_queue", { token: queueToken });
    });
  }
  async function syncMetadata() {
    await refresh();
    currentVn?.reload();
  }
  async function runQueue(mode: Mode) {
    if (queueToken) {
      if (mode === "maintenance") queueAgain = true;
      return;
    }
    if (mode === "maintenance" && metadataStatus?.deferred) return;
    const token = crypto.randomUUID();
    const events = new Channel<Progress>();
    events.onmessage = (value) => {
      if (queueToken === token && value.total) queueProgress = value;
    };
    queueToken = token;
    queueProgress = null;
    try {
      const latest = await invoke<Progress>("start_vndb_queue", { mode, token, events });
      if (queueToken !== token) return;
      queueProgress = latest;
      if (latest.done) await syncMetadata();
      if (latest.total || metadataStatus) await loadMetadata();
    } catch (e) {
      if (queueToken === token) error = String(e);
    } finally {
      if (queueToken === token) {
        queueToken = "";
        const repeat = queueAgain && !queueProgress?.cancelled && !queueProgress?.deferred;
        queueAgain = false;
        if (repeat) void runQueue("maintenance");
      }
    }
  }

  function schedule(options: ScanOptions) {
    window.clearInterval(timer);
    if (options.roots.length && options.minutes > 0) {
      timer = window.setInterval(checkFolders, options.minutes * 60_000);
    }
  }

  const hasSteamGames = $derived(library.games.some(hasSteamApp));
  $effect(() => {
    if (!hasSteamGames) return;
    let check = 0;
    function detectSteam() {
      const request = ++check;
      void invoke<{ method: SteamClient }>("steam_client").then(client => {
        if (request === check) steamAvailable = client.method !== "unavailable";
      }).catch(() => {
        // A transient detection error should not prevent trying a Steam link.
        if (request === check) steamAvailable = true;
      });
    }
    detectSteam();
    const stopChecking = on(window, "focus", detectSteam);
    return () => {
      check++;
      stopChecking();
    };
  });

  onMount(() => {
    const update = () => (reduced = preference.matches);
    preference.addEventListener("change", update);
    void windowSize();
    releases.start();
    void attempt(async () => {
      await refresh();
      const intents = new Channel<number>();
      intents.onmessage = (id) => {
        if (!library.games.some((game) => game.id === id)) {
          error = tr("Игра из ярлыка не найдена в этой библиотеке.");
          return;
        }
        gameAction(id, { type: "play" });
      };
      await invoke("watch_shortcuts", { events: intents });
      await backups.refresh();
      const options = await invoke<ScanOptions>("scan_options");
      schedule(options);
      if (options.startup) await checkFolders();
      void runQueue("maintenance");
    });
    return () => {
      releases.reset();
      preference.removeEventListener("change", update);
      backups.stop();
      window.clearInterval(timer);
    };
  });
  async function restored() {
    releases.reset();
    clearSizes();
    backups.stop();
    backupRun = undefined;
    metadataStatus = undefined;
    queueProgress = null;
    queueToken = "";
    queueAgain = false;
    window.clearInterval(timer);
    takeReview();
    sidebarMenu = null;
    offsets.grid = offsets.list = 0;
    offsets.anchor = undefined;
    offsets.focusId = null;
    filters = emptyFilters();
    filtersOpen = false;
    group = "all";
    query = "";
    adding = false;
    collection = "";
    history = navigate(initial(), { page: "settings" });
    loadedSessions = "none";
    drafts.clear();
    notes.clear();
    conflicts.clear();
    shortSessions.clear();
    draft = gameEdit();
    await refresh();
    await backups.refresh();
  }
  const drafts = new SvelteMap<number, typeof draft>();
  const notes = new SvelteMap<number, NoteDraft>();
  const activeChanges = $derived(item && hasChanges(item, draft) ? item.id : undefined);
  const edited = $derived(editedGames(drafts.keys(), notes.keys(), activeChanges));
  const pendingEdits = $derived(edited.length > 0);
  // The native close handler needs one bit, never the text or the edited game IDs.
  function reportPending(pending: boolean) {
    void invoke("mark_unsaved_edits", { pending }).catch((reason) => (error = String(reason)));
  }
  $effect(() => {
    reportPending(pendingEdits);
  });
  async function visitEditor() {
    const id = nextEditor(edited, item?.id);
    const game = library.games.find((row) => row.id === id);
    if (!game) return;
    select(game);
    const target = editorTarget(gameEdit(game), draft, notes.has(game.id));
    detailTab = target.tab;
    await rendered();
    if (item?.id !== game.id) return;
    const field = content.querySelector<HTMLElement>(`#game-${target.field}`);
    const section = field?.closest("details");
    if (section) section.open = true;
    field?.focus();
    field?.scrollIntoView({ block: "nearest" });
  }
  function open(next: typeof history) {
    if (history.current === next.current) {
      history = next;
      return;
    }
    if (item) {
      if (hasChanges(item, draft)) drafts.set(item.id, { ...draft });
      else {
        drafts.delete(item.id);
        conflicts.delete(item.id);
      }
    }
    if (page === "library" && filtered.length) offsets[options.grid ? "grid" : "list"] = content.scrollTop;
    history = next;
    content.scrollTop = 0;
    detailTab = "description";
    collectionQuery = "";
    loadedSessions = "none";
    if (library.sessions.length) library = { ...library, sessions: [] };
    if (sessionScope(next.current) !== "none") void attempt(refresh);
    const game = library.games.find((g) => g.id === next.current.id);
    if (game) {
      draft = drafts.get(game.id) ?? gameEdit(game);
      drafts.delete(game.id);
    }
  }
  function visit(place: Place) {
    open(navigate(history, place));
  }
  function travel(direction: Direction) {
    open(step(history, direction, (id) => library.games.some((g) => g.id === id)));
  }
  function keyboard(searchBox: HTMLInputElement) {
    return on(window, "keydown", (event) => {
      if (document.querySelector("dialog[open]") || event.defaultPrevented || event.isComposing) return;
      if (event.target === searchBox && event.key === "Escape") {
        event.preventDefault();
        query = "";
        searchBox.blur();
        return;
      }
      if (event.target === searchBox && event.key === "Enter" && filtered.length === 1) {
        event.preventDefault();
        searchBox.blur();
        select(filtered[0]);
        return;
      }
      if (item && event.ctrlKey && event.code === "KeyS" && !event.altKey && !event.metaKey && !event.shiftKey) {
        event.preventDefault();
        if (activeChanges !== undefined) void saveGame(item);
        return;
      }
      if (event.ctrlKey && !event.altKey && !event.metaKey && !event.shiftKey && event.code === "KeyF") {
        event.preventDefault();
        searchBox.focus();
        searchBox.select();
        return;
      }
      if (event.key === "F5" && page !== "scan") {
        event.preventDefault();
        visit({ page: "scan" });
        return;
      }
      const direction = keyDirection(event);
      if (direction) {
        event.preventDefault();
        travel(direction);
      }
    });
  }
  function mouse(event: MouseEvent) {
    if (document.querySelector("dialog[open]")) return;
    if (event.button !== 3 && event.button !== 4) return;
    event.preventDefault();
    if (event.type === "mouseup") travel(event.button === 3 ? "back" : "forward");
  }
  function select(g: Game) {
    visit({ page: "detail", id: g.id });
  }
  function browse(key = "all") {
    group = key;
    visit({ page: "library" });
  }
  let artwork = $state<{ id: number; kind: ArtKind } | null>(null);
  const artGame = $derived(library.games.find((row) => row.id === artwork?.id));
  function setArt(game: number, kind: ArtKind) {
    artwork = { id: game, kind };
  }
  let savingGame = $state(false);
  async function saveGame(game: Game) {
    if (savingGame || pendingFields.length || !draft.title.trim()) return;
    savingGame = true;
    const submitted = { ...draft };
    try {
      await attempt(async () => {
        const saved = await invoke<boolean>("edit_game", { game: game.id, edit: editPayload(game, submitted) });
        await refreshSnapshot(saved ? { id: game.id, submitted } : undefined);
        if (!saved) error = tr("Карточка изменилась. Проверьте значения перед сохранением. Черновик сохранён в этом окне.");
      });
    } finally {
      savingGame = false;
    }
  }
  function changeOptions(change: Partial<Options>) {
    return execute("library_options", { options: { ...options, ...change } });
  }
  async function setMembership(input: HTMLInputElement, collection: number, game: number) {
    const add = input.checked;
    // Keep the last confirmed state visible until the write and refresh succeed.
    input.checked = !add;
    if (changingMembership) return;
    changingMembership = true;
    try {
      await execute("membership", { collection, game, add });
    } finally {
      changingMembership = false;
    }
  }
  async function saveWidth(width: number) {
    await changeOptions({ width });
    if (pendingWidth === width) pendingWidth = null;
  }
  function execute(command: string, args: Record<string, unknown>) {
    return attempt(async () => {
      await invoke(command, args);
      await refresh();
    });
  }
  const ticks = new SvelteMap<number, Tick>();
  let readTotal = $derived(item && loadedSessions === item.id ? gameReading(item, library.sessions) : null);
  let tick = $derived(item ? ticks.get(item.id) : undefined);
  const shortSessions = new SvelteMap<number, boolean>();
  const windowStatus = new SvelteMap<number, string>();
  const scaling = new SvelteMap<number, ScaleEvent>();
  let gallery: ReturnType<typeof Gallery> | undefined = $state();
  function windowAction(game: number, action: import("./shortcuts").Action) {
    void attempt(async () => {
      windowStatus.delete(game);
      await invoke("game_window", { game, action });
    });
  }
  function closeGame(game: number) {
    void attempt(async () => {
      windowStatus.delete(game);
      await invoke("close_game", { game });
    });
  }
  let restoreWhenDone = false;
  function play(id: number, resume = false) {
    if (running.includes(id)) return;
    running.push(id);
    shortSessions.delete(id);
    const events = new Channel<PlayEvent>();
    events.onmessage = (event) => {
      if (!running.includes(id)) return;
      if (event.kind === "scaling") {
        if (event.active) scaling.set(id, event);
        else scaling.delete(id);
        if (event.error) error = tr("Не удалось выполнить масштабирование.") + " " + event.error;
        return;
      }
      if (event.kind === "window") {
        windowStatus.set(id, tr(event.message));
        if (event.captured && item?.id === id) gallery?.reloadShots();
        if (!event.captured) error = tr(event.message);
        return;
      }
      if (event.kind === "tick") {
        ticks.set(id, event);
        return;
      }
      const current = library.games.find((g) => g.id === id);
      if (current) current.status = startedStatus(current.status, event.changed);
      if (item?.id === id) draft.status = startedStatus(draft.status, event.changed);
      const unsaved = drafts.get(id);
      if (unsaved) drafts.set(id, { ...unsaved, status: startedStatus(unsaved.status, event.changed) });
      restoreWhenDone ||= event.restore;
      if (event.minimize) void attempt(() => appWindow.minimize());
    };
    void attempt(async () => {
      try {
        const kept = await invoke<boolean>(resume ? "resume_game" : "play", { game: id, events });
        if (!kept) shortSessions.set(id, true);
      } finally {
        ticks.delete(id);
        scaling.delete(id);
        windowStatus.delete(id);
        running = running.filter((x) => x !== id);
        if (!running.length && restoreWhenDone) {
          restoreWhenDone = false;
          void attempt(() => appWindow.unminimize());
        }
        await refresh();
      }
    });
  }
  function add() {
    folderPicker = { game: null };
  }
  async function added(id: number) {
    await refresh();
    query = "";
    group = "all";
    const selected = games.find((x) => x.id === id);
    if (selected) select(selected);
    void runQueue("maintenance");
  }
  function addExecutable() {
    folderPicker = null;
    void attempt(async () => {
      const id = await invoke<number | null>("add_game");
      if (id !== null) await added(id);
    });
  }
  function folderApplied(id: number) {
    clearSizes();
    const relocating = folderPicker?.game !== null;
    folderPicker = null;
    takeReview();
    void attempt(() => relocating ? refresh() : added(id));
  }
</script>

{#snippet widthSlider()}
  <input
    class="width-slider"
    type="range"
    aria-label={tr("Ширина обложки")}
    aria-valuetext={coverWidth + " px"}
    title={tr("Ширина обложки") + " · " + coverWidth + " px"}
    min="120"
    max="320"
    step="5"
    value={coverWidth}
    oninput={(e) => {
      const width = e.currentTarget.valueAsNumber;
      pendingWidth = width === options.width ? null : width;
    }}
    onpointercancel={() => (pendingWidth = null)}
    onchange={(e) => saveWidth(e.currentTarget.valueAsNumber)}
  />
{/snippet}

{#snippet waitingForHistory()}
  {#if sessionLoadFailed}
    <button onclick={() => attempt(refresh)}>{tr("Повторить")}</button>
  {:else}
    <span role="status">{tr("Загрузка…")}</span>
  {/if}
{/snippet}

<svelte:window
  ondrop={(event) => event.preventDefault()}
  onresize={windowSize}
  onmousedown={mouse}
  onmouseup={mouse}
/>

<div
  class={["window", { motion: motion ?? !reduced, "google-sans": appFont === "GoogleSans" }]}
  style={Object.entries(theme)
    .filter(([, v]) => String(v).startsWith("#"))
    .map(([k, v]) => "--" + k + ":" + v)
    .join(";")}
  style:color-scheme={theme.dark ? "dark" : "light"}
>
  <header data-tauri-drag-region="deep" class={{ compact: options.compact }}>
    <div class="brand"><img src={logo} alt="" draggable="false" />fluo</div>
    {#if history.back.length}
      <button aria-label={tr("Назад")} title={tr("Назад (Alt+←)")} onclick={() => travel("back")}
        ><ArrowLeft /></button
      >
    {/if}
    {#if history.forward.length}
      <button aria-label={tr("Вперёд")} title={tr("Вперёд (Alt+→)")} onclick={() => travel("forward")}
        ><ArrowRight /></button
      >
    {/if}
    <button
      aria-label={tr("Библиотека")}
      class={{ active: page === "library" || page === "detail" }}
      onclick={() => visit({ page: "library" })}
      ><LibraryBig /> <span class="nav-label">{tr("Библиотека")}</span></button
    >
    <button
      aria-label={tr("Статистика")}
      class={{ active: page === "stats" }}
      onclick={() => visit({ page: "stats" })}
      ><ChartNoAxesCombined /> <span class="nav-label">{tr("Статистика")}</span></button
    >
    <button
      aria-label={tr("Лотерея")}
      title={tr("Лотерея")}
      disabled={!lottery.length}
      onclick={() => select(lottery[Math.floor(Math.random() * lottery.length)])}><Dice5 /></button
    >
    <div class="search">
      <label for="library-search"><Search /></label>
      <input
        id="library-search"
        placeholder={tr("Поиск по библиотеке")}
        aria-label={tr("Поиск")}
        {@attach keyboard}
        bind:this={searchInput}
        bind:value={query}
        onfocus={() => visit({ page: "library" })}
        oninput={() => visit({ page: "library" })}
      />
      {#if query}
        <button
          aria-label={tr("Очистить поиск")}
          title={tr("Очистить поиск")}
          onclick={() => {
            query = "";
            searchInput.focus();
          }}><X /></button>
      {/if}
    </div>
    <button aria-label={tr("Добавить игру")} title={tr("Добавить игру")} onclick={add}><Plus /></button>
    <button
      aria-label={tr("Поиск игр")}
      title={tr("Поиск игр (F5)")}
      class={{ active: page === "scan" }}
      onclick={() => visit({ page: "scan" })}><RefreshCw /></button
    >
    <button
      aria-label={tr("Настройки")}
      class={{ active: page === "settings" }}
      onclick={() => visit({ page: "settings" })}><Settings /></button
    >
    <div class="caption">
      <button title={tr("Свернуть")} aria-label={tr("Свернуть")} onclick={() => attempt(() => appWindow.minimize())}
        ><Minus /></button
      >
      <button
        title={maximized ? tr("Восстановить") : tr("Развернуть")}
        aria-label={maximized ? tr("Восстановить") : tr("Развернуть")}
        onclick={() => attempt(() => appWindow.toggleMaximize())}
      >
        {#if maximized}<Copy />{:else}<Square />{/if}
      </button>
      <button
        class="close"
        title={tr("Закрыть")}
        aria-label={tr("Закрыть")}
        onclick={() => attempt(() => appWindow.close())}><X /></button
      >
    </div>
  </header>
  <aside>
    <h3>
      {tr("Категории")}<button
        title={tr("Настроить категории")}
        aria-label={tr("Настроить категории")}
        onclick={(e) => openSidebarMenu(e, {})}><Ellipsis /></button
      >
    </h3>
    {#each categories as [key, title, Icon], index (key)}
      {#if categoryVisible(key, counts[index], group, options.categories)}
        <button
          class={{ active: group === key }}
          onclick={() => browse(key)}
          oncontextmenu={(e) => {
            if (key === "all") e.preventDefault();
            else openSidebarMenu(e, { key });
          }}
        >
          <Icon />
          <div class="category-name" {title}>{title}</div>
          <span>{counts[index]}</span>
        </button>
      {/if}
    {/each}
    <h3>
      {tr("Коллекции")}<button aria-label={tr("Создать коллекцию")} onclick={() => (adding = !adding)}><Plus /></button
      >
    </h3>
    {#if adding}
      <form
        onsubmit={(e) => {
          e.preventDefault();
          void attempt(async () => {
            await invoke("create_collection", { name: collection });
            collection = "";
            adding = false;
            await refresh();
          });
        }}
      >
        <input
          bind:value={collection}
          aria-label={tr("Название коллекции")}
          placeholder={tr("Название")}
          required
        /><button aria-label={tr("Создать")}><Check /></button>
      </form>
    {/if}
    {#each library.collections as c (c.id)}
      <div class="collection-row">
        <button
          oncontextmenu={(e) => openSidebarMenu(e, { collection: c })}
          class={{ active: group === "c" + c.id, target: dropTarget === c.id }}
          onclick={() => browse("c" + c.id)}
          ondragover={(e) => {
            if (dragging !== null) {
              e.preventDefault();
              dropTarget = c.id;
            }
          }}
          ondragleave={() => (dropTarget = null)}
          ondrop={(e) => dropGame(e, c.id)}
          ><Folder />{c.name}<span>{c.games.filter((id) => visibleIds.has(id)).length}</span></button
        >
        <button
          class="collection-more"
          aria-label={(tr("Действия с коллекцией") + " ") + c.name}
          onclick={(e) => openSidebarMenu(e, { collection: c })}><Ellipsis /></button
        >
      </div>
    {/each}
  </aside>
  <main bind:this={content}>
    {#if error}<div class="alert" role="alert">
        {tr(error)}<button aria-label={tr("Скрыть ошибку")} onclick={() => (error = "")}><X /></button>
      </div>{/if}
    {#if releases.notice}
      <div class="alert found" role="status">
        {tr("Доступна новая версия")} · Fluo {releases.notice}
        <button onclick={() => {
          releases.notice = "";
          settingsTab = "about";
          if (page !== "settings") visit({ page: "settings" });
        }}>{tr("Что изменилось")}</button>
        <button aria-label={tr("Скрыть уведомление")} onclick={() => (releases.notice = "")}><X /></button>
      </div>
    {/if}
    {#if shortcutName}
      <div class="alert found" role="status">
        {tr("На рабочем столе создан ярлык «")}{shortcutName}»
        <button aria-label={tr("Скрыть уведомление")} onclick={() => (shortcutName = "")}><X /></button>
      </div>
    {/if}
    {#if review && page !== "scan"}
      <button class="found" onclick={() => visit({ page: "scan" })}>
        <FolderSearch />{tr("Найдены изменения (")}{reviewCount(review.plan)})<ChevronRight />
      </button>
    {/if}
    {#key page}
      <section class={{ "settings-layout": ready && page === "settings" }}>
        {#if !ready}
          <p>{tr("Открытие библиотеки…")}</p>
        {:else if page === "scan"}
          <ScanPanel
            detectSteam={options.detect_steam}
            showGame={(id) => visit({ page: "detail", id })}
            playing={running.length > 0}
            onrelocated={async () => {
              clearSizes();
              await refresh();
            }}
            {takeReview}
            onschedule={schedule}
            onapplied={async () => {
              clearSizes();
              await refresh();
              void runQueue("maintenance");
            }}
            showLibrary={() => {
              query = "";
              browse();
            }}
          />
        {:else if page === "settings"}
          <div class="settings-index">
            <h1>{tr("Настройки")}</h1>
            <nav aria-label={tr("Разделы настроек")}>
              {#each settingsPages as [key, title, Icon] (key)}
                <button
                  class={{ active: settingsTab === key }}
                  aria-current={settingsTab === key ? "page" : undefined}
                  onclick={() => openSettingsPage(key)}
                >
                  <Icon />{title}
                </button>
              {/each}
            </nav>
          </div>
          <div class="settings-content">
            {#if settingsTab === "about"}
              <AboutPanel isolated={profileLabels.isolated} releaseHint={profileLabels.releases} />
            {:else if settingsTab === "backup"}
              <BackupPanel playing={running.length > 0} {pendingEdits} onrestored={restored} {backupRun} reschedule={() => backups.refresh()} />
            {:else if settingsTab === "discord"}
              <DiscordSettings />
            {:else if settingsTab === "scaling"}
              <ScalingSettings />
            {:else if settingsTab === "keys" || settingsTab === "shots" || settingsTab === "overlay"}
              {#key settingsTab}<WindowSettings page={settingsTab} />{/key}
            {:else if settingsTab === "account"}
              <AccountSettings updated={refresh} />
            {:else if settingsTab === "vndb"}
              {#if metadataStatus}
                <MetadataSettings
                  status={metadataStatus}
                  busy={!!queueToken}
                  progress={queueProgress}
                  save={saveMetadata}
                  cancel={cancelQueue}
                  discard={discardQueue}
                  run={runQueue}
                  reviewCount={games.filter((g) => byGroup(g, "review", now)).length}
                  review={() => {
                    query = "";
                    filters = emptyFilters();
                    browse("review");
                  }}
                />
              {:else}<p role="status">{tr("Загружаем настройки VNDB…")}</p>{/if}
              <SteamGridKey />
            {:else if settingsTab === "translation"}
              <TranslationSettings />
            {:else if settingsTab === "launch" || settingsTab === "time"}
              <TrackingSettings
                prefs={tracking}
                {tools}
                saveTool={(change) => execute("change_locale", { change })}
                launch={settingsTab === "launch"}
                save={(change) => execute("change_tracking", { change })}
              />
              {#if settingsTab === "time" && reader}
                {#key JSON.stringify([reader, readingEnabled])}
                  <ReadingSettings
                    prefs={reader}
                    enabled={readingEnabled}
                    playing={running.length > 0}
                    save={(prefs) => execute("set_reading", { prefs })}
                    disable={() => execute("stop_reading", {})}
                  />
                {/key}
              {/if}
            {:else if settingsTab === "stats"}
              <StatsSettings
                prefs={statsPrefs}
                save={(change) => execute("change_stats", { change })}
                show={() => visit({ page: "stats" })}
              />
            {:else if settingsTab === "library"}
              <div class="panel">
                <h3>{tr("Папки и сканирование")}</h3>
                <label class="toggle"
                  >{tr("Визуальные новеллы из Steam")}<input
                    type="checkbox"
                    role="switch"
                    checked={options.detect_steam}
                    onchange={(e) => changeOptions({ detect_steam: e.currentTarget.checked })}
                  /></label
                >
                <p>{tr("Если выключить, Fluo будет искать игры в папках Steam как в обычных папках, без проверки через VNDB.")}</p>
                <button onclick={() => visit({ page: "scan" })}
                  ><FolderSearch />{tr("Поиск игр и исключения")}<ChevronRight /></button
                >
              </div>
              <div class="panel library-visibility">
                <h3>{tr("Фильтры")}</h3>
                <label class="toggle"
                  >{tr("Скрывать теги-спойлеры")}<input
                    type="checkbox"
                    role="switch"
                    checked={options.hide_spoiler_tags}
                    onchange={(e) => changeOptions({ hide_spoiler_tags: e.currentTarget.checked })}
                  /></label
                >
                <label class="toggle"
                  >{tr("Показывать теги VNDB 18+")}<input
                    type="checkbox"
                    role="switch"
                    checked={options.show_ero_tags}
                    onchange={(e) => changeOptions({ show_ero_tags: e.currentTarget.checked })}
                  /></label
                >
              </div>
              <div class="panel library-visibility">
                <h3>{tr("Видимость игр")}</h3>
                <label class="toggle"
                  >{tr("Показывать скрытые игры")}<input
                    type="checkbox"
                    role="switch"
                    checked={options.show_hidden}
                    onchange={(e) => changeOptions({ show_hidden: e.currentTarget.checked })}
                  /></label
                >
                <p>{tr("Скрытые игры остаются в базе и сохраняют историю запусков.")}</p>
              </div>
            {:else}
              <h2 class="appearance-title"><Palette />{tr("Внешний вид")}</h2>
              <div class="panel appearance">
                <h3>{tr("Тема")} <span>{tr(theme.name)}</span></h3>
                <div class="themes">
                  {#each themes as t (t.id)}
                    <button
                      class="palette"
                      aria-pressed={t.id === themeId}
                      style:background={t.mid
                        ? "linear-gradient(115deg," + t.sidebar + "," + t.mid + "," + t.end + ")"
                        : t.bg}
                      style:color={t.text}
                      onclick={() => execute("appearance", { theme: t.id, animations: motion })}
                    >
                      <svg viewBox="0 0 170 80" preserveAspectRatio="none" aria-hidden="true">
                        <circle cx="130" cy="27" r="13" fill={t.secondary} opacity=".82" />
                        {#if ["Midnight", "Amoled", "Iris"].includes(t.id)}
                          <circle cx="135" cy="21" r="12" fill={t.bg} />
                          <path
                            d="M92 10l2 4 4 2-4 1-2 5-1-5-5-1 5-2z M155 12v6m-3-3h6"
                            stroke={t.text}
                            fill={t.text}
                          />
                        {/if}
                        {#if ["Midnight", "Amoled", "Light"].includes(t.id)}
                          <path d="M46 80L99 39L118 53L146 28L170 46V80Z" fill={t.accent} opacity=".53" />
                          <path d="M133 41L146 28L142 41L147 38L132 51Z" fill={t.text} opacity=".42" />
                        {:else}
                          <path d="M40 80 Q70 28 114 49T178 23V80Z" fill={t.accent} opacity=".48" />
                        {/if}
                        <path d="M42 80 Q83 44 117 61T174 41V80Z" fill={t.secondary} opacity=".56" />
                        <path d="M70 80Q100 67 131 68T170 59V80Z" fill={t.accent} opacity=".6" />
                      </svg>
                      <strong>{tr(t.name)}</strong>
                      <div class="dots">
                        <i style:background={t.accent}></i><i style:background={t.secondary}></i><i
                          style:background={t.panel}
                        ></i>
                      </div>
                      {#if t.id === themeId}<b><Check /></b>{/if}
                    </button>
                  {/each}
                </div>
                <label class="toggle language">
                  {tr("Язык интерфейса")}
                  <select
                    aria-label={tr("Язык интерфейса")}
                    value={locale.language}
                    disabled={savingChoice}
                    onchange={(event) => changeChoice(event.currentTarget, "language")}
                  >
                    {#each Object.entries(languages) as [code, name] (code)}
                      <option value={code} lang={code}>{name}</option>
                    {/each}
                  </select>
                </label>
                <label class="toggle language">
                  {tr("Шрифт интерфейса (бета)")}
                  <select
                    aria-label={tr("Шрифт интерфейса (бета)")}
                    value={appFont}
                    disabled={savingChoice}
                    onchange={(event) => changeChoice(event.currentTarget, "font")}
                  >
                    <option value="System">{tr("Системный (Segoe UI)")}</option>
                    <option value="GoogleSans">Google Sans</option>
                  </select>
                </label>
                <label class="toggle"
                  >{tr("Раздельные панели фильтров")}<input
                    type="checkbox"
                    role="switch"
                    checked={options.split_filters}
                    onchange={(e) => changeOptions({ split_filters: e.currentTarget.checked })}
                  /></label
                >
                <label class="toggle"
                  >{tr("Размывать обложки с пометкой 18+ в VNDB")}<input
                    type="checkbox"
                    role="switch"
                    checked={options.blur}
                    onchange={(e) => changeOptions({ blur: e.currentTarget.checked })}
                  /></label
                >
                <div class="toggle">{tr("Ширина обложки")} · {coverWidth} px {@render widthSlider()}</div>
                <label class="toggle"
                  >{tr("Плавные анимации")}<input
                    type="checkbox"
                    role="switch"
                    checked={motion ?? !reduced}
                    onchange={(e) =>
                      execute("appearance", { theme: themeId, animations: e.currentTarget.checked })}
                  /></label
                >
                <label class="toggle"
                  >{tr("Компактные кнопки «Библиотека» и «Статистика»")}<input
                    type="checkbox"
                    role="switch"
                    checked={options.compact}
                    onchange={(e) => changeOptions({ compact: e.currentTarget.checked })}
                  /></label
                >
              </div>
            {/if}
          </div>
        {:else if page === "stats"}
          {#key library}
            <Activity
              games={library.games}
              prefs={statsPrefs}
              {statuses}
              {format}
              {select}
              refresh={() => attempt(refresh)}
              settings={() => {
                settingsTab = "stats";
                visit({ page: "settings" });
              }}
            />
          {/key}
        {:else if page === "detail" && item}
          {#if item.banner}<Artwork game={item} kind="banner" blur={options.blur} />{/if}
          <div class="detail-title">
            {#if item.cover}<div class="detail-cover">
                <Artwork game={item} blur={options.blur} />
              </div>{/if}
            <div>
              <h1>{item.title}</h1>
              <div class="game-path">
                <p>{item.folder}</p>
                {#if item.missing}
                  <small>{tr("Папка не найдена")}</small>
                {:else}
                  <button disabled={running.length > 0} onclick={() => gameAction(item.id, { type: "relocate" })}>
                    <FolderSearch />{tr("Изменить папку игры")}
                  </button>
                  {#key item.id + ":" + item.folder}<DiskUsage game={item} />{/key}
                {/if}
              </div>
              <div class="bar">
                {#key item.id}<LaunchEditor
                    bind:this={currentLaunch}
                    game={item.id}
                    disabled={running.includes(item.id)}
                    {refresh}
                  />{/key}
                {#key item.id}<ScalingSettings game={item.id} />{/key}
                <button onclick={() => gameAction(item.id, { type: "folder" })}><FolderOpen />{tr("Папка игры")}</button>
                {#if hasSteamApp(item)}
                  <button disabled={!steamAvailable} title={steamAvailable ? undefined : tr("Клиент Steam не найден")}
                    onclick={() => gameAction(item.id, { type: "steam" })}><Gamepad2 />{tr("Открыть в Steam")}</button>
                {/if}
                <button onclick={() => setArt(item.id, "cover")}><ImagePlus />{tr("Обложка")}</button>
                <button onclick={() => setArt(item.id, "banner")}><ImageIcon />{tr("Баннер")}</button>
              </div>
            </div>
          </div>
          <div class="panel">
            <div class="bar">
              {#if !running.includes(item.id) && item.missing}
                <button class="primary" disabled={running.length > 0} onclick={() => gameAction(item.id, { type: "relocate" })}>
                  <FolderSearch />{tr("Укажите новую папку игры")}
                </button>
              {:else if !running.includes(item.id) && !item.exe}
                <button class="primary" onclick={() => currentLaunch?.open()}><Settings />{tr("Указать файл запуска")}</button>
              {:else}
                <button class="primary" onclick={() => gameAction(item.id, { type: "play" })}
                  ><Play />{running.includes(item.id) ? tr("Перейти к игре") : tr("Играть")}</button
                >
              {/if}
              <button
                aria-label={tr("Избранное")}
                aria-pressed={draft.favorite}
                onclick={() => (draft.favorite = !draft.favorite)}
                ><Star fill={draft.favorite ? theme.star : "none"} /></button
              >
              <select aria-label={tr("Статус")} bind:value={draft.status}
                >{#each statuses as title, i (title)}<option value={i}>{title}</option>{/each}</select
              >
            </div>
            <dl class="play-summary">
              <div><dt>{tr("Время в игре")}</dt><dd>{format(item.total_seconds)}</dd></div>
              <div><dt>{tr("Последний запуск")}</dt><dd>{lastPlayed(locale.language, item.last_played, now)}</dd></div>
              <div>
                <dt>{tr("Последняя сессия")}</dt>
                <dd>{item.last_session_seconds > 0 ? format(item.last_session_seconds) : "—"}</dd>
              </div>
              {#if readTotal}
                <div><dt>{tr("Прочитано символов")}</dt><dd>{readTotal.chars.toLocaleString(locale.language)}</dd></div>
                <div><dt>{tr("Строк")}</dt><dd>{readTotal.lines.toLocaleString(locale.language)}</dd></div>
                {#if readTotal.speed !== null}
                  <div><dt>{tr("Символов в час")}</dt><dd>{readTotal.speed.toLocaleString(locale.language)}</dd></div>
                {/if}
              {/if}
            </dl>
            {#if running.includes(item.id)}
              <p role="status">
                {#if tick}
                  {tr(modes[tick.mode])} · {format(tick.seconds)}
                  {#if tick.reader || tick.chars > 0}
                    · {tick.chars.toLocaleString(locale.language)} {tr("симв. ·")} {tick.lines.toLocaleString(locale.language)} {tr("стр.")}
                    {#if sessionRate(tick.seconds, tick.chars)}
                      · {sessionRate(tick.seconds, tick.chars)?.toLocaleString(locale.language)} {tr("симв/ч")}
                    {/if}
                    {#if reader && tick.reader}
                      <br /><small>{readingStatus(reader, tick.reader, tr)}</small>
                    {/if}
                  {/if}
                {:else}{tr("Запуск игры…")}{/if}
              </p>
              <div class="bar">
                <button onclick={() => item && windowAction(item.id, "MinimizeGame")}><Minus />{tr("Свернуть игру")}</button>
                <button onclick={() => item && windowAction(item.id, "RestoreGame")}><Square />{tr("Вернуть игру")}</button>
                <button onclick={() => item && closeGame(item.id)}><X />{tr("Закрыть игру")}</button>
                {#key item.id}
                  <WindowPicker game={item.id} scaling={scaling.has(item.id)} />
                {/key}
                <button onclick={() => item && windowAction(item.id, "Screenshot")}><Camera />{tr("Сделать скриншот")}</button>
                <button onclick={() => item && windowAction(item.id, "ToggleOverlay")}><Layers />{tr("Показать или скрыть оверлей")}</button>
                <button aria-pressed={scaling.has(item.id)} onclick={() => item && windowAction(item.id, "ToggleUpscale")}>
                  <Scaling />{scaling.has(item.id) ? tr("Отключить масштабирование") : tr("Включить масштабирование")}
                </button>
              </div>
              {#if scaling.has(item.id)}<small role="status">{scaleStatus(scaling.get(item.id), tr)}</small>{/if}
              {#if windowStatus.get(item.id)}<small role="status">{windowStatus.get(item.id)}</small>{/if}
            {:else if shortSessions.has(item.id)}
              <p role="status">
                {tr("Короткая сессия не сохранена. Минимальную длительность можно изменить в разделе «Учёт времени».")}
              </p>
            {/if}
            <div class="bar">
              <div class="quick-score" role="group" aria-label={tr("Моя оценка")}>
                {#each [1, 2, 3, 4, 5, 6, 7, 8, 9, 10] as n (n)}
                  <button
                    class={{ active: draft.rating === n }}
                    aria-pressed={draft.rating === n}
                    onclick={() => (draft.rating = n)}>{n}</button
                  >
                {/each}
              </div>
              <label class="score"
                >{tr("Моя оценка")} <input
                  type="number"
                  min="1"
                  max="10"
                  step="0.1"
                  placeholder="—"
                  bind:value={draft.rating}
                /> {tr("из 10")}</label
              >
              {#if draft.rating != null}<button
                  aria-label={tr("Убрать оценку")}
                  title={tr("Убрать оценку")}
                  onclick={() => (draft.rating = undefined)}><X /></button
                >{/if}
              <label><input type="checkbox" bind:checked={draft.hidden} />{tr("Скрыть игру")}</label>
              {#if activeChanges !== undefined}
                <button
                  title={tr("Отменить правки в карточке")}
                  aria-label={tr("Отменить правки в карточке")}
                  disabled={savingGame}
                  onclick={() => {
                    if (!item) return;
                    draft = gameEdit(item);
                    conflicts.delete(item.id);
                  }}><Undo2 /></button>
              {/if}
              <button
                id="game-save"
                class="save"
                disabled={activeChanges === undefined || savingGame || pendingFields.length > 0 || !draft.title.trim()}
                onclick={() => saveGame(item)}><Save />{savingGame ? tr("Сохранение…") : tr("Сохранить")}</button
              >
            </div>
            {#if pendingFields.length}
              <DraftConflicts mine={draft} saved={gameEdit(item)} fields={pendingFields} {statuses} resolve={resolveField} />
            {/if}
          </div>
          <div class="detail-tabs" role="tablist" aria-label={tr("Карточка игры")}>
            {#each detailTabs as [key, title], index (key)}
              <button
                role="tab"
                id={"detail-tab-" + key}
                aria-controls={"detail-panel-" + (key === "people" || key === "tags" ? "cast" : key)}
                aria-selected={detailTab === key}
                tabindex={detailTab === key ? 0 : -1}
                onclick={() => (detailTab = key)}
                onkeydown={(event) => navigateDetail(event, index)}
              >{title}</button>
            {/each}
          </div>
          <div id="detail-panel-description" role="tabpanel" aria-labelledby="detail-tab-description" hidden={detailTab !== "description"}>
            {#key item.id}
              <VndbPane
                game={item}
                {notes}
                changed={refresh}
                bind:this={currentVn}
                openAccount={() => {
                  settingsTab = "account";
                  visit({ page: "settings" });
                  content.scrollTop = 0;
                }}
              />
            {/key}
          </div>
          <div class="panel detail-info" id="detail-panel-info" role="tabpanel" aria-labelledby="detail-tab-info" hidden={detailTab !== "info"}>
            <details class="metadata">
              <summary>{tr("Название и переводчик")}</summary>
              <div class="writing">
                <label
                  >{tr("Название игры")}
                  <input id="game-title" aria-label={tr("Название игры")} bind:value={draft.title} required />
                  {#if !draft.title.trim()}<small>{tr("Введите название игры")}</small>{/if}
                </label>
                <label
                  >{tr("Переводчик")}
                  <input
                    id="game-translator"
                    aria-label={tr("Переводчик")}
                    bind:value={draft.translator}
                    placeholder={tr("Из выбранного релиза")}
                  />
                  <small>{tr("Несколько имён можно разделить запятыми.")}</small>
                </label>
              </div>
              {#if item.metadata.developers.length}
                <p>{tr("Разработчик —")} {item.metadata.developers.join(", ")}</p>
              {/if}
            </details>
            <div class="writing">
              <label>{tr("Заметки")}<textarea id="game-notes" rows="4" bind:value={draft.notes}></textarea></label>
              <label>{tr("Мой отзыв")}<textarea id="game-review" rows="4" bind:value={draft.review}></textarea></label>
            </div>
            {#if library.collections.length}
              {#key item.id}
                <details class="game-collections">
                  <summary>
                    {tr("Коллекции")} ({memberships.length})
                    <small>{memberships.slice(0, 2).map((c) => c.name).join(", ")}{memberships.length > 2 ? "…" : ""}</small>
                  </summary>
                  {#if library.collections.length > 8 || collectionQuery}
                    <input
                      type="search"
                      aria-label={tr("Поиск по коллекциям")}
                      placeholder={tr("Поиск по коллекциям")}
                      bind:value={collectionQuery}
                    />
                  {/if}
                  <div class="membership-list" aria-busy={changingMembership}>
                    {#each collectionChoices as c (c.id)}
                      <label>
                        <input
                          type="checkbox"
                          disabled={changingMembership}
                          checked={c.games.includes(item.id)}
                          onchange={(e) => setMembership(e.currentTarget, c.id, item.id)}
                        />
                        {c.name}
                      </label>
                    {:else}
                      <p>{tr("Ничего не найдено")}</p>
                    {/each}
                  </div>
                </details>
              {/key}
            {/if}
          </div>
          <div
            class="panel detail-info"
            id="detail-panel-cast"
            role="tabpanel"
            aria-labelledby={detailTab === "people" ? "detail-tab-people" : "detail-tab-tags"}
            hidden={detailTab !== "people" && detailTab !== "tags"}
          >
            {#if detailTab === "people" || detailTab === "tags"}
              {#if item.vndb_id}
                {#key item.id + ":" + item.vndb_id}
                  <Characters game={item.id} vn={item.vndb_id} page={detailTab} hideSpoilers={options.hide_spoiler_tags} />
                {/key}
              {:else}
                <p>{tr("Чтобы увидеть персонажей и теги, свяжите игру с VNDB.")}</p>
                <button class="primary" onclick={linkFromDetail}>{tr("Найти запись VNDB")}</button>
              {/if}
            {/if}
          </div>
          <div class="panel detail-info" id="detail-panel-genres" role="tabpanel" aria-labelledby="detail-tab-genres" hidden={detailTab !== "genres"}>
            <h3>{tr("Жанры в библиотеке")}</h3>
            <p>{item.metadata.genres.join(", ") || tr("Нет жанров")}</p>
            <label
              >{tr("Свои жанры")}
              <textarea
                id="game-genres"
                aria-label={tr("Свои жанры")}
                rows="2"
                placeholder={tr("По одному жанру в строке")}
                bind:value={draft.genres}
              ></textarea>
            </label>
          </div>
          <div id="detail-panel-screenshots" role="tabpanel" aria-labelledby="detail-tab-screenshots" hidden={detailTab !== "screenshots"}>
            {#key item.id}<Gallery bind:this={gallery} game={item.id} {refresh} />{/key}
          </div>
          <div id="detail-panel-sessions" role="tabpanel" aria-labelledby="detail-tab-sessions" hidden={detailTab !== "sessions"}>
            {#if detailTab === "sessions"}
              {#if loadedSessions === item.id}
                {#key item.id}<SessionHistory rows={library.sessions} {refresh} />{/key}
              {:else}
                {@render waitingForHistory()}
              {/if}
            {/if}
          </div>
        {:else if !library.games.length}
          <div class="empty">
            <div class="badge"><LibraryBig /></div>
            <h1>{tr("Добавьте первую игру")}</h1>
            <p>
              {tr("Выберите файл .exe или папку игры.")}
              {#if profileLabels.hint}<br />{profileLabels.hint}{/if}
            </p>
            <div class="bar">
              <button class="primary" onclick={add}><Plus />{tr("Добавить игру")}</button>
              <button onclick={() => visit({ page: "scan" })}><FolderSearch />{tr("Найти игры в папке")}</button>
            </div>
          </div>
        {:else}
          <div class="bar catalog-header">
            <h1>
              <span title={catalogTitle}>{catalogTitle}</span>
              <small>{filtered.length}</small>
            </h1>
            <button
              aria-expanded={filtersOpen}
              aria-controls={filtersOpen ? "library-filters" : undefined}
              class={{ active: filtersOpen || applied.count > 0 }}
              onclick={() => {
                filtersOpen = !filtersOpen;
                if (filtersOpen) content.scrollTop = 0;
              }}
              ><SlidersHorizontal />{tr("Фильтры")}{applied.count ? " (" + applied.count + ")" : ""}</button
            >
            {#if !fixedOrder}
              <select
                aria-label={tr("Сортировка")}
                value={options.sort}
                onchange={(e) => changeOptions({ sort: e.currentTarget.value as Sort })}
              >
                {#each Object.entries(sorts) as [key, label] (key)}<option value={key}>{tr(label)}</option
                  >{/each}
              </select>
              <button
                aria-label={options.descending ? tr("По возрастанию") : tr("По убыванию")}
                title={options.descending ? tr("По возрастанию") : tr("По убыванию")}
                onclick={() => changeOptions({ descending: !options.descending })}
              >
                {#if options.descending}<ArrowDown />{:else}<ArrowUp />{/if}
              </button>
            {/if}
            <button
              title={tr("Сетка")}
              aria-label={tr("Сетка")}
              class={{ active: options.grid }}
              aria-pressed={options.grid}
              onclick={() => changeOptions({ grid: true })}><LayoutGrid /></button
            >
            <button
              title={tr("Список")}
              aria-label={tr("Список")}
              class={{ active: !options.grid }}
              aria-pressed={!options.grid}
              onclick={() => changeOptions({ grid: false })}><List /></button
            >
            {#if options.grid}
              <div class="cover-size">
                <ImageIcon aria-hidden="true" />
                {@render widthSlider()}
                <ImageIcon aria-hidden="true" />
              </div>
            {/if}
          </div>
          {#if filtersOpen}
            <FilterPanel {choices} bind:filters split={options.split_filters} count={applied.count} />
          {/if}
          {#if !games.length}
            <p>{tr("Все игры скрыты.")}</p>
            <button class="primary" onclick={() => changeOptions({ show_hidden: true })}
              >{tr("Показать скрытые игры")}</button
            >
          {:else if filtered.length}
            <CatalogWindow games={filtered} grid={options.grid} width={coverWidth} {offsets}>
              {#snippet card(item: Game, index: number)}
                <div
                  role="listitem"
                  aria-posinset={index + 1}
                  aria-setsize={filtered.length}
                  class={["card-wrap", { compact: !options.grid }]}
                >
                  <CatalogCard
                    game={item}
                    grid={options.grid}
                    blur={options.blur}
                    status={statuses[item.status]}
                    star={theme.star}
                    {now}
                    playing={running.includes(item.id)}
                    busy={running.length > 0}
                    {steamAvailable}
                    open={(keyboard) => {
                      offsets.focusId = keyboard ? item.id : null;
                      select(item);
                    }}
                    action={(type) => gameAction(item.id, { type })}
                    menu={(event) => openMenu(event, item)}
                    drag={() => { dragging = item.id; }}
                    endDrag={stopDrag}
                  />
                </div>
              {/snippet}
            </CatalogWindow>
          {:else}
            <div>
              <p>{tr("Нет игр по выбранным условиям")}</p>
              {#if applied.count || query}
                <button
                  onclick={() => {
                    filters = emptyFilters();
                    query = "";
                    content.scrollTop = 0;
                  }}><X />{tr("Сбросить поиск и фильтры")}</button
                >
              {/if}
            </div>
          {/if}
        {/if}
      </section>
    {/key}
  </main>
  {#if artwork && artGame}
    <ArtPicker
      game={artGame}
      initial={artwork.kind}
      blur={options.blur}
      {refresh}
      close={() => (artwork = null)}
    />
  {/if}
  {#if folderPicker}
    <GameFolder
      game={folderPicker.game}
      playing={running.length > 0}
      close={() => (folderPicker = null)}
      file={addExecutable}
      applied={folderApplied}
    />
  {/if}
  {#if sidebarMenu}
    <SidebarMenu
      target={sidebarMenu}
      {options}
      items={categoryRows}
      selected={group}
      {refresh}
      close={() => (sidebarMenu = null)}
    />
  {/if}
  {#if menu && menuGame}
    {#key `${menuGame.id}:${menuGame.folder}`}
      <GameMenu
        game={menuGame}
        collections={library.collections}
        {statuses}
        anchor={menu}
        playing={running.includes(menuGame.id)}
        busy={running.length > 0}
        {steamAvailable}
        close={() => (menu = null)}
        choose={(action) => {
          if (menu) gameAction(menu.id, action);
        }}
      />
    {/key}
  {/if}
  <footer>
    {#if pendingEdits}
      <button class="queue-status" title={tr("Открыть следующую карточку с несохранёнными изменениями")} onclick={visitEditor}>
        {tr("Несохранённые изменения")} · {edited.length}
      </button>
    {/if}
    {#if queueText}<button class="queue-status" onclick={showQueue}>{queueText}</button>{/if}
    {gameCount(locale.language, games.length)} · {format(games.reduce((s, g) => s + g.total_seconds, 0))} {profileLabels.status}
  </footer>
</div>
