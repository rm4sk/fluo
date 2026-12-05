using System.Windows;
using System.Windows.Controls;
using System.Windows.Documents;
using System.Windows.Media;
using Fluo.App.Dialogs;
using Fluo.App.ViewModels;
using Fluo.Core;
using Fluo.Core.Models;
using Fluo.Core.Vndb;

namespace Fluo.App.Services;

/// <summary>Диалоги интеграции с аккаунтом VNDB: подключение, первичная синхронизация, конфликты, подробности по игре.</summary>
public static class VndbUi
{
    private static VndbSyncService Sync => AppServices.Sync;
    private static Brush B(string key) => (Brush)Application.Current.FindResource(key);

    private static TextBlock T(string text, double size = 13.5, bool bold = false, string brush = "TextBrush", bool wrap = true) => new()
    {
        Text = text, FontSize = size, FontWeight = bold ? FontWeights.SemiBold : FontWeights.Normal, Foreground = B(brush),
        TextWrapping = wrap ? TextWrapping.Wrap : TextWrapping.NoWrap, TextTrimming = wrap ? TextTrimming.None : TextTrimming.CharacterEllipsis,
        VerticalAlignment = VerticalAlignment.Center,
    };

    public static void Attach()
    {
        Sync.ReviewNeeded += n => AppServices.Toasts.Show("Изменения на VNDB",
            $"Найдено расхождений с личным списком VNDB: {n}. Ничего не перезаписано — выберите, какую версию оставить.",
            ToastKind.Warning, "Просмотреть", () => ShowReview(), seconds: 12);
        Sync.AuthProblem += msg => AppServices.Toasts.Show("Аккаунт VNDB", msg, ToastKind.Warning, "Настройки", OpenAccountSettings, seconds: 12);
    }

    public static void OpenAccountSettings()
    {
        SettingsViewModel.PendingSection = "vndbaccount";
        (Application.Current.MainWindow as MainWindow)?.ViewModel.ShowSettingsCommand.Execute(null);
    }

    // ============================ Подключение ============================
    /// <summary>Подключение аккаунта по токену VNDB API (официальный механизм авторизации Kana). Возвращает true при успехе.</summary>
    public static async Task<bool> ConnectInteractiveAsync()
    {
        var sp = new StackPanel { Width = 560 };
        var intro = new TextBlock { TextWrapping = TextWrapping.Wrap, LineHeight = 20, Foreground = B("SubTextBrush") };
        intro.Inlines.Add(new Run("VNDB API v2 авторизует приложения по личному токену. Чтобы получить токен:\n"));
        intro.Inlines.Add(new Run("1. Войдите на "));
        var link = new Hyperlink(new Run("vndb.org")) { NavigateUri = new Uri("https://vndb.org/"), Foreground = B("AccentBrush") };
        link.RequestNavigate += (_, e) => Shell.OpenUrl(e.Uri.ToString());
        intro.Inlines.Add(link);
        intro.Inlines.Add(new Run(" и откройте свой профиль → вкладка «Applications» (Приложения).\n2. Создайте новый токен и отметьте разрешения "));
        intro.Inlines.Add(new Run("listread") { FontWeight = FontWeights.SemiBold });
        intro.Inlines.Add(new Run(" (чтение списка) и "));
        intro.Inlines.Add(new Run("listwrite") { FontWeight = FontWeights.SemiBold });
        intro.Inlines.Add(new Run(" (изменение списка).\n3. Скопируйте токен и вставьте его ниже."));
        sp.Children.Add(intro);
        sp.Children.Add(T("Токен VNDB", 11, true, "MutedBrush"));
        ((TextBlock)sp.Children[^1]).Margin = new Thickness(0, 14, 0, 5);
        var box = new PasswordBox { Padding = new Thickness(8, 6, 8, 6) };
        sp.Children.Add(box);
        var status = T("", 12.5, false, "MutedBrush");
        status.Margin = new Thickness(0, 10, 0, 0);
        sp.Children.Add(status);
        sp.Children.Add(new TextBlock
        {
            Text = "Токен хранится только на этом компьютере в зашифрованном виде (Windows DPAPI) и не записывается в журналы. Отключить аккаунт можно в любой момент — локальная библиотека при этом не изменяется.",
            TextWrapping = TextWrapping.Wrap, FontSize = 12, Foreground = B("MutedBrush"), Margin = new Thickness(0, 12, 0, 0),
        });

        var d = new DialogWindow { Heading = "Подключение аккаунта VNDB", BodyContent = sp };
        d.AddButton("Отмена", -1);
        var ok = d.AddButton("Подключить", 1, "accent", true);
        bool success = false, busy = false;
        d.CanClose = r =>
        {
            if (r < 0) return !busy;
            if (busy) return false;
            var token = box.Password.Trim();
            if (token.Length == 0) { status.Text = "Вставьте токен."; status.Foreground = B("WarningBrush"); return false; }
            busy = true; ok.IsEnabled = false;
            status.Text = "Проверка токена…"; status.Foreground = B("MutedBrush");
            _ = Task.Run(async () =>
            {
                try
                {
                    var info = await Sync.ConnectAsync(token, CancellationToken.None);
                    d.Dispatcher.Invoke(() => { success = true; d.Close(); });
                }
                catch (Exception ex)
                {
                    var msg = ex is VndbException { IsAuthError: true } && !ex.Message.Contains("разрешени") ? "Токен не принят VNDB: он недействителен или отозван." : ex.Message;
                    d.Dispatcher.Invoke(() => { status.Text = msg; status.Foreground = B("DangerBrush"); busy = false; ok.IsEnabled = true; });
                }
            });
            return false;
        };
        d.Loaded += (_, _) => box.Focus();
        d.ShowFor();
        if (!success) return false;
        AppServices.Toasts.Show("Аккаунт VNDB подключён", $"{AppServices.Settings.Current.VndbUsername} ({AppServices.Settings.Current.VndbUserId})", ToastKind.Success);
        if (!AppServices.Settings.Current.VndbInitialSyncDone)
        {
            if (Dialogs.Dialogs.Confirm("Первичная синхронизация",
                    "Сейчас Fluo загрузит ваш личный список VNDB, сопоставит его с библиотекой по VNDB ID и покажет, какие данные различаются. " +
                    "Ничего не будет изменено без вашего подтверждения.", "Продолжить", "Позже"))
                await RunInitialSyncAsync();
        }
        return true;
    }

    // ============================ Первичная синхронизация ============================
    public static async Task RunInitialSyncAsync()
    {
        InitialSyncPlan plan;
        AppServices.Toasts.Show("Загрузка списка VNDB…", null, ToastKind.Info, seconds: 3);
        try { plan = await Task.Run(() => Sync.BuildInitialPlanAsync(CancellationToken.None)); }
        catch (Exception ex)
        {
            Dialogs.Dialogs.Error("Не удалось получить список VNDB", ex.Message + "\n\nЛокальные данные не изменены. Повторите позже.");
            return;
        }

        var root = new StackPanel { Width = 900 };
        root.Children.Add(T($"В личном списке VNDB записей: {plan.UlistTotal}. Сопоставлено с библиотекой по VNDB ID: {plan.MatchedGames}. " +
                            $"Совпадающих значений: {plan.EqualFields}." +
                            (plan.ServerOnlyEntries > 0 ? $" Записей списка, которых нет в библиотеке: {plan.ServerOnlyEntries} — они не изменяются." : ""),
            13, false, "SubTextBrush"));
        root.Children.Add(T("Игровое время не импортируется и не отправляется: в VNDB API нет поля для фактического времени прохождения.", 12, false, "MutedBrush"));
        ((TextBlock)root.Children[^1]).Margin = new Thickness(0, 6, 0, 0);

        var scroll = new ScrollViewer { MaxHeight = 470, VerticalScrollBarVisibility = ScrollBarVisibility.Auto, Margin = new Thickness(0, 12, 0, 0) };
        var body = new StackPanel();
        scroll.Content = body;

        if (plan.Links.Count > 0)
        {
            body.Children.Add(Header("Связать игры без VNDB ID (найдено единственное совпадение по названию)"));
            foreach (var l in plan.Links)
            {
                var cb = new CheckBox { Margin = new Thickness(0, 4, 0, 4), IsChecked = l.Accept };
                cb.Content = $"«{l.Game.DisplayTitle}»  →  {l.VnId}  «{l.VnTitle}»";
                cb.Checked += (_, _) => l.Accept = true;
                cb.Unchecked += (_, _) => l.Accept = false;
                body.Children.Add(cb);
            }
        }

        if (plan.Items.Count > 0)
        {
            body.Children.Add(Header("Различающиеся данные — выберите, какое значение оставить"));
            body.Children.Add(BulkButtons(plan.Items));
            body.Children.Add(ReviewTable(plan.Items));
        }
        else body.Children.Add(T("Данные лаунчера и VNDB уже совпадают — изменений не требуется.", 13, false, "SuccessBrush"));
        root.Children.Add(scroll);
        root.Children.Add(T("Перед применением будет создана резервная копия локальной базы.", 12, false, "MutedBrush"));
        ((TextBlock)root.Children[^1]).Margin = new Thickness(0, 10, 0, 0);

        var d = new DialogWindow { Heading = "Первичная синхронизация с VNDB", BodyContent = root };
        d.AddButton("Отмена", -1);
        d.AddButton("Применить", 1, "accent", true);
        if (d.ShowFor() != 1) return;

        try
        {
            // Связывание подтверждённых игр (с загрузкой метаданных)
            foreach (var l in plan.Links.Where(l => l.Accept))
            {
                try { await AppServices.Metadata.LinkAsync(l.Game, l.VnId, CancellationToken.None, keepTitle: true); }
                catch (Exception ex)
                {
                    Log.Warn($"Связывание {l.VnId}: {ex.Message}");
                    l.Game.VndbId = l.VnId; l.Game.IdentifyState = IdentifyState.Linked;
                    AppServices.Library.Save(l.Game);
                    AppServices.MetaQueue.EnqueueRefresh(l.Game);
                }
                AppServices.Library.NotifyUpdated(l.Game);
            }
            Sync.ApplyInitialPlan(plan);
            AppServices.Toasts.Show("Первичная синхронизация выполнена", "Изменения из лаунчера отправляются в VNDB.", ToastKind.Success);
            _ = Sync.ProcessAsync(full: true, CancellationToken.None, manual: true);
        }
        catch (Exception ex) { Dialogs.Dialogs.Error("Синхронизация не выполнена", ex.Message); }
    }

    private static TextBlock Header(string text)
    {
        var t = T(text, 14, true);
        t.Margin = new Thickness(0, 14, 0, 8);
        return t;
    }

    private static readonly string[] ChoiceNames = { "Решить позже", "Лаунчер → VNDB", "VNDB → лаунчер" };

    private static FrameworkElement BulkButtons(List<SyncReviewItem> items)
    {
        var sp = new WrapPanel { Margin = new Thickness(0, 0, 0, 8) };
        sp.Children.Add(T("Для всех: ", 12.5, false, "MutedBrush"));
        foreach (var (text, choice) in new[] { ("из лаунчера в VNDB", SyncChoice.UseLocal), ("из VNDB в лаунчер", SyncChoice.UseServer), ("решить позже", SyncChoice.Skip) })
        {
            var b = new Button { Content = text, Padding = new Thickness(10, 3, 10, 3), Margin = new Thickness(6, 0, 0, 0), Style = (Style)Application.Current.FindResource("GhostButton") };
            b.Click += (_, _) =>
            {
                foreach (var it in items) it.Choice = choice;
                foreach (var cb in _combos.Where(c => c.Tag is SyncReviewItem x && items.Contains(x))) cb.SelectedIndex = (int)choice;
            };
            sp.Children.Add(b);
        }
        return sp;
    }

    private static readonly List<ComboBox> _combos = new();

    private static FrameworkElement ReviewTable(List<SyncReviewItem> items)
    {
        _combos.Clear();
        var sp = new StackPanel();
        sp.Children.Add(Row(new[] { T("Игра", 11, true, "MutedBrush"), T("Поле", 11, true, "MutedBrush"), T("В лаунчере", 11, true, "MutedBrush"),
            T("В VNDB", 11, true, "MutedBrush"), T("Решение", 11, true, "MutedBrush") }, false));
        foreach (var it in items)
        {
            var kind = it.Kind switch { "conflict" => "изменено и в лаунчере, и на VNDB", "incoming" => "изменено на VNDB", _ => "" };
            var game = new StackPanel();
            game.Children.Add(T(it.Game.DisplayTitle, 13, true, "TextBrush", wrap: false));
            if (kind.Length > 0) game.Children.Add(T(kind, 11.5, false, it.Kind == "conflict" ? "WarningBrush" : "MutedBrush"));
            var local = T(LocalDisplay(it.Game, it.Field, it.LocalValue), 12.5, false, "SubTextBrush");
            var server = T(VndbSyncService.Display(it.Field, it.ServerValue), 12.5, false, "SubTextBrush");
            local.ToolTip = it.Field == SyncFields.Notes ? it.LocalValue : null;
            server.ToolTip = it.Field == SyncFields.Notes ? it.ServerValue : null;
            var cb = new ComboBox { ItemsSource = ChoiceNames, SelectedIndex = (int)it.Choice, Width = 160, Tag = it };
            cb.SelectionChanged += (_, _) => it.Choice = (SyncChoice)Math.Max(0, cb.SelectedIndex);
            _combos.Add(cb);
            sp.Children.Add(Row(new FrameworkElement[] { game, T(SyncFields.Name(it.Field), 12.5), local, server, cb }, true));
        }
        return sp;
    }

    private static string LocalDisplay(Game g, string field, string enc) => field switch
    {
        SyncFields.Status => Fluo.Core.Stats.StatisticsService.StatusName(g.Status) + $" ({VndbSyncService.VndbStatusName(enc)})",
        _ => VndbSyncService.Display(field, enc),
    };

    private static Border Row(IReadOnlyList<FrameworkElement> cells, bool line)
    {
        var g = new Grid();
        foreach (var w in new[] { 230.0, 80, 220, 220, 170 }) g.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(w) });
        for (int i = 0; i < cells.Count; i++)
        {
            Grid.SetColumn(cells[i], i);
            cells[i].Margin = new Thickness(0, 0, 10, 0);
            g.Children.Add(cells[i]);
        }
        return new Border { Child = g, Padding = new Thickness(0, 7, 0, 7), BorderBrush = B("LineBrush"), BorderThickness = new Thickness(0, line ? 1 : 0, 0, 0) };
    }

    // ============================ Конфликты ============================
    public static void ShowReview()
    {
        var items = Sync.GetReviewItems();
        if (items.Count == 0) { Dialogs.Dialogs.Info("Синхронизация VNDB", "Нет изменений, требующих решения."); return; }
        var root = new StackPanel { Width = 900 };
        root.Children.Add(T("Эти поля изменились на сайте VNDB после последней синхронизации. Если поле менялось только на VNDB, по умолчанию предлагается " +
                            "принять значение VNDB; если и в лаунчере, и на VNDB — выберите версию сами. Ничего не перезаписывается без вашего решения.", 13, false, "SubTextBrush"));
        root.Children.Add(BulkButtons(items));
        ((FrameworkElement)root.Children[^1]).Margin = new Thickness(0, 12, 0, 8);
        root.Children.Add(new ScrollViewer { MaxHeight = 470, VerticalScrollBarVisibility = ScrollBarVisibility.Auto, Content = ReviewTable(items) });
        var d = new DialogWindow { Heading = $"Изменения на VNDB ({items.Count})", BodyContent = root };
        d.AddButton("Закрыть", -1);
        d.AddButton("Применить", 1, "accent", true);
        if (d.ShowFor() != 1) return;
        try
        {
            if (items.Count(i => i.Choice == SyncChoice.UseServer) >= 5) Sync.BackupDatabase("vndb-import");
            Sync.ApplyChoices(items);
        }
        catch (Exception ex) { Dialogs.Dialogs.Error("Ошибка", ex.Message); }
    }

    // ============================ Подробности по игре ============================
    public static void ShowGameDetails(Game g)
    {
        var info = Sync.GetGameInfo(g);
        var root = new StackPanel { Width = 820 };
        root.Children.Add(T($"{g.DisplayTitle} · {g.VndbId}", 14, true));
        var sp = new StackPanel { Margin = new Thickness(0, 10, 0, 0) };
        sp.Children.Add(DetailRow(new[] { "Поле", "В лаунчере", "Подтверждено VNDB", "Состояние", "Изменено / синхр." }, header: true));
        foreach (var f in info)
        {
            var state = VndbSyncService.StateName(f.State) + (f.Error != null ? $"\n{f.Error}" : "") +
                        (f.ConflictValue != null ? $"\nНа VNDB сейчас: {VndbSyncService.Display(f.Field, f.ConflictValue)}" : "");
            sp.Children.Add(DetailRow(new[]
            {
                SyncFields.Name(f.Field), LocalDisplay(g, f.Field, f.LocalValue),
                f.ServerValue == null ? "—" : VndbSyncService.Display(f.Field, f.ServerValue), state,
                $"{Format.Date(f.LocalModifiedUtc)}\n{Format.Date(f.SyncedUtc)}",
            }, header: false, stateBrush: StateBrush(f.State)));
        }
        sp.Children.Add(DetailRow(new[]
        {
            "Игровое время", Format.Duration(g.TotalSeconds), "—", "Поле поддерживается только локально:\nсинхронизация игрового времени с VNDB не поддерживается напрямую", "",
        }, header: false, stateBrush: "MutedBrush"));
        root.Children.Add(sp);
        var log = Sync.GetLog(500).Where(l => l.GameId == g.Id).Take(8).ToList();
        if (log.Count > 0)
        {
            root.Children.Add(Header("Последние операции"));
            foreach (var l in log)
                root.Children.Add(T($"{l.TimeUtc.ToLocalTime():dd.MM.yyyy HH:mm} · {l.Operation} · {l.Result} · {l.Message}", 12, false, l.Result == "ok" ? "SubTextBrush" : "WarningBrush"));
        }
        var d = new DialogWindow { Heading = "Подробности синхронизации VNDB", BodyContent = root };
        if (info.Any(i => i.State == FieldSyncState.Conflict))
        {
            var b = d.AddButton("Разрешить конфликты…", 2);
            b.Click += (_, _) => { };
        }
        d.AddButton("Закрыть", 0, "accent", true);
        if (d.ShowFor() == 2) ShowReview();
    }

    public static string StateBrush(FieldSyncState s) => s switch
    {
        FieldSyncState.Synced => "SuccessBrush",
        FieldSyncState.Pending or FieldSyncState.Running => "AccentBrush",
        FieldSyncState.Error => "DangerBrush",
        FieldSyncState.Conflict => "WarningBrush",
        _ => "MutedBrush",
    };

    private static Border DetailRow(string[] cells, bool header, string stateBrush = "SubTextBrush")
    {
        var g = new Grid();
        foreach (var w in new[] { 110.0, 180, 160, 230, 140 }) g.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(w) });
        for (int i = 0; i < cells.Length; i++)
        {
            var t = header ? T(cells[i], 11, true, "MutedBrush") : T(cells[i], 12.5, i == 0, i == 3 ? stateBrush : i == 0 ? "TextBrush" : "SubTextBrush");
            t.Margin = new Thickness(0, 0, 10, 0);
            t.VerticalAlignment = VerticalAlignment.Top;
            Grid.SetColumn(t, i);
            g.Children.Add(t);
        }
        return new Border { Child = g, Padding = new Thickness(0, 7, 0, 7), BorderBrush = B("LineBrush"), BorderThickness = new Thickness(0, header ? 0 : 1, 0, 0) };
    }

    // ============================ Удаление записи ============================
    public static async Task DeleteEntryAsync(Game g)
    {
        if (!Dialogs.Dialogs.Confirm("Удалить из списка VNDB",
                $"Удалить «{g.DisplayTitle}» ({g.VndbId}) из вашего личного списка на VNDB? Будут удалены статус, оценка и Notes этой записи на сайте.\n\n" +
                "Локальные данные в лаунчере не изменятся. Автоматическая синхронизация этой игры будет приостановлена, пока вы не включите её снова.",
                "Удалить из списка VNDB", danger: true)) return;
        try
        {
            await Sync.DeleteEntryAsync(g, CancellationToken.None);
            AppServices.Toasts.Show("Запись удалена из списка VNDB", g.DisplayTitle, ToastKind.Success);
        }
        catch (Exception ex) { Dialogs.Dialogs.Error("Не удалось удалить запись", ex.Message); }
    }
}
