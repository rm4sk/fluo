using System.ComponentModel;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using Fluo.App.Services;
using Fluo.App.ViewModels;

namespace Fluo.App;

public partial class MainWindow : Window
{
    public MainViewModel ViewModel { get; }
    private readonly ClipboardMonitor _clipboardMonitor = new();

    public MainWindow()
    {
        Motion.Initialize();
        InitializeComponent();
        ViewModel = new MainViewModel();
        DataContext = ViewModel;
        var s = AppServices.Settings.Current;
        Width = Math.Max(MinWidth, s.WindowWidth);
        Height = Math.Max(MinHeight, s.WindowHeight);
        WindowStartupLocation = WindowStartupLocation.CenterScreen;
        if (s.WindowMaximized) WindowState = WindowState.Maximized;
        SourceInitialized += (_, _) =>
        {
            ThemeManager.ApplyTitleBar(this);
            _clipboardMonitor.Attach(this);
            UiLocalizer.Attach(this);
            if (System.Windows.Interop.HwndSource.FromHwnd(new System.Windows.Interop.WindowInteropHelper(this).Handle) is { } hs)
                hs.AddHook(OnWndProc);
        };
        StateChanged += (_, _) =>
        {
            MaxBtn.Content = WindowState == WindowState.Maximized ? "\uE923" : "\uE922";
            // В развёрнутом состоянии WindowChrome выходит за край экрана — компенсируем
            RootGrid.Margin = WindowState == WindowState.Maximized ? new Thickness(7) : new Thickness(0);
        };
        ViewModel.PropertyChanged += OnVmChanged;
        NavLib.IsChecked = true;
        UpdateStatusRight();
        AppServices.Library.GamesChanged += () => Dispatcher.BeginInvoke(UpdateStatusRight);
        AppServices.Library.GameUpdated += _ => Dispatcher.BeginInvoke(UpdateStatusRight);
        LocalizationService.LanguageChanged += () => Dispatcher.BeginInvoke(UpdateStatusRight);
        PreviewKeyDown += OnPreviewKey;
        PreviewMouseDown += OnPreviewMouseDown;
#if DEBUG
        StartTestHook();
#endif
    }

#if DEBUG
    // Только для отладочной сборки: автотесты навигации без мыши.
    // Команды в Data\Temp\test-cmd.txt: «open <название>», «back», «home»; результат — в test-out.txt.
    private System.Windows.Threading.DispatcherTimer? _testTimer;
    private void StartTestHook()
    {
        var cmdFile = System.IO.Path.Combine(Fluo.Core.AppPaths.TempDir, "test-cmd.txt");
        var outFile = System.IO.Path.Combine(Fluo.Core.AppPaths.TempDir, "test-out.txt");
        _testTimer = new System.Windows.Threading.DispatcherTimer { Interval = TimeSpan.FromMilliseconds(300) };
        _testTimer.Tick += (_, _) =>
        {
            if (!System.IO.File.Exists(cmdFile)) return;
            string cmd;
            try { cmd = System.IO.File.ReadAllText(cmdFile).Trim(); System.IO.File.Delete(cmdFile); } catch { return; }
            string res = "ok";
            if (cmd.StartsWith("open "))
            {
                var g = AppServices.Library.Games.FirstOrDefault(x => x.Title == cmd[5..]);
                if (g != null) ViewModel.OpenGame(g); else res = "not found";
            }
            else if (cmd == "back") ViewModel.GoBackCommand.Execute(null);
            else if (cmd == "home") ViewModel.GoHome();
            else res = "unknown";
            System.IO.File.WriteAllText(outFile, res);
        };
        _testTimer.Start();
    }
#endif

    private void UpdateStatusRight()
    {
        var games = AppServices.Library.Games;
        var hours = games.Sum(g => g.TotalSeconds) / 3600.0;
        StatusRight.Text = $"{games.Count} {Format.Plural(games.Count, "игра", "игры", "игр")} · {hours:0.#} ч в играх" + (Fluo.Core.AppPaths.IsPortable ? " · portable" : "");
    }

    private void OnVmChanged(object? sender, PropertyChangedEventArgs e)
    {
        if (e.PropertyName == nameof(MainViewModel.CurrentPage))
        {
            var page = ViewModel.CurrentPage;
            if (page is LibraryViewModel)
            {
                PageHost.Visibility = Visibility.Collapsed;
                PageHost.Content = null;
                SettingsHost.Visibility = Visibility.Collapsed;
                LibraryHost.Visibility = Visibility.Visible;
                Motion.Enter(LibraryHost);
            }
            else if (page is SettingsViewModel settings)
            {
                LibraryHost.Visibility = Visibility.Collapsed;
                PageHost.Visibility = Visibility.Collapsed;
                PageHost.Content = null;
                if (SettingsHost.Content == null) SettingsHost.Content = settings;
                SettingsHost.Visibility = Visibility.Visible;
                Motion.Enter(SettingsHost);
            }
            else
            {
                LibraryHost.Visibility = Visibility.Collapsed;
                SettingsHost.Visibility = Visibility.Collapsed;
                PageHost.Content = page;
                PageHost.Visibility = Visibility.Visible;
                Motion.Enter(PageHost);
            }
        }
        if (e.PropertyName == nameof(MainViewModel.ActiveTab))
        {
            NavLib.IsChecked = ViewModel.ActiveTab == "library";
            NavStats.IsChecked = ViewModel.ActiveTab == "stats";
        }
    }

    public void BringToFront()
    {
        if (WindowState == WindowState.Minimized) WindowState = WindowState.Normal;
        Show();
        Activate();
        Topmost = true;
        Topmost = false;
    }

    private void OnPreviewKey(object sender, KeyEventArgs e)
    {
        if (e.Key == Key.F && Keyboard.Modifiers == ModifierKeys.Control) { SearchBox.Focus(); SearchBox.SelectAll(); e.Handled = true; }
        else if ((e.Key == Key.Back || e.Key == Key.Left) && Keyboard.Modifiers == ModifierKeys.Alt || e.Key == Key.BrowserBack)
        {
            if (ViewModel.CanGoBack) { ViewModel.GoBackCommand.Execute(null); e.Handled = true; }
        }
        else if (e.Key == Key.Right && Keyboard.Modifiers == ModifierKeys.Alt || e.Key == Key.BrowserForward)
        {
            if (ViewModel.CanGoForward) { ViewModel.GoForwardCommand.Execute(null); e.Handled = true; }
        }
        else if (e.Key == Key.F5) { ViewModel.ScanCommand.Execute(null); e.Handled = true; }
    }

    private IntPtr OnWndProc(IntPtr hwnd, int msg, IntPtr wParam, IntPtr lParam, ref bool handled)
    {
        // WM_APPCOMMAND: поддержка аппаратных и драйверных кнопок мыши/клавиатуры «Назад» и «Вперёд»
        if (msg == 0x0319)
        {
            int cmd = (int)((lParam.ToInt64() >> 16) & 0xFFFF);
            if (cmd == 1 && ViewModel.CanGoBack) { ViewModel.GoBackCommand.Execute(null); handled = true; }
            else if (cmd == 2 && ViewModel.CanGoForward) { ViewModel.GoForwardCommand.Execute(null); handled = true; }
        }
        return IntPtr.Zero;
    }

    private void OnPreviewMouseDown(object sender, MouseButtonEventArgs e)
    {
        if (e.ChangedButton == MouseButton.XButton1)
        {
            if (ViewModel.CanGoBack) ViewModel.GoBackCommand.Execute(null);
            e.Handled = true;
        }
        else if (e.ChangedButton == MouseButton.XButton2)
        {
            if (ViewModel.CanGoForward) ViewModel.GoForwardCommand.Execute(null);
            e.Handled = true;
        }
    }

    private void OnNavLibrary(object sender, RoutedEventArgs e) => ViewModel.GoHome();

    private void OnSidebarClick(object sender, RoutedEventArgs e)
    {
        if (sender is FrameworkElement { Tag: SidebarItem item })
        {
            if (ViewModel.CurrentPage != ViewModel.Library) ViewModel.GoHome();
            ViewModel.Library.SelectedCategory = item;
        }
    }

    /// <summary>Меню «Показать или скрыть категории»: галочка — категория видна; «Автоматически» — пустые скрываются сами.</summary>
    private void OnCategoriesMenu(object sender, RoutedEventArgs e)
    {
        var lib = ViewModel.Library;
        var menu = new ContextMenu { PlacementTarget = (UIElement)sender, Placement = System.Windows.Controls.Primitives.PlacementMode.Bottom };
        foreach (var c in lib.Categories.Where(c => c.Key != "all"))
        {
            var pinned = c.Pinned;
            var mi = new MenuItem
            {
                Header = c.Name + (pinned == null ? (c.Count > 0 ? "" : "  (пусто — скрыта)") : pinned.Value ? "  · всегда" : "  · скрыта вручную"),
                IsCheckable = true,
                IsChecked = c.IsVisible,
                StaysOpenOnClick = true,
            };
            var key = c.Key;
            mi.Click += (_, _) =>
            {
                lib.SetCategoryVisibility(key, mi.IsChecked);
                var item = lib.Categories.First(x => x.Key == key);
                mi.Header = item.Name + (mi.IsChecked ? "  · всегда" : "  · скрыта вручную");
            };
            menu.Items.Add(mi);
        }
        menu.Items.Add(new Separator());
        var auto = new MenuItem { Header = "Автоматически: скрывать пустые категории" };
        auto.Click += (_, _) => lib.ResetCategoryVisibility();
        menu.Items.Add(auto);
        menu.IsOpen = true;
    }

    private void OnCategoryItemMenu(object sender, ContextMenuEventArgs e)
    {
        if (sender is not FrameworkElement { Tag: SidebarItem item } fe) { e.Handled = true; return; }
        var lib = ViewModel.Library;
        var menu = new ContextMenu();
        if (item.Key == "all") { e.Handled = true; return; }
        var hide = new MenuItem { Header = "Скрыть категорию" };
        hide.Click += (_, _) => lib.SetCategoryVisibility(item.Key, false);
        menu.Items.Add(hide);
        var always = new MenuItem { Header = "Показывать, даже если пусто", IsCheckable = true, IsChecked = item.Pinned == true };
        always.Click += (_, _) => lib.SetCategoryVisibility(item.Key, always.IsChecked ? true : null);
        menu.Items.Add(always);
        menu.Items.Add(new Separator());
        var all = new MenuItem { Header = "Настроить категории…" };
        all.Click += (_, _) => OnCategoriesMenu(fe, new RoutedEventArgs());
        menu.Items.Add(all);
        fe.ContextMenu = menu;
    }

    private void OnRenameCollection(object sender, RoutedEventArgs e)
    {
        if (((sender as MenuItem)?.Parent as ContextMenu)?.PlacementTarget is FrameworkElement { Tag: SidebarItem item })
            ViewModel.Library.RenameCollectionCommand.Execute(item);
    }

    private void OnDeleteCollection(object sender, RoutedEventArgs e)
    {
        if (((sender as MenuItem)?.Parent as ContextMenu)?.PlacementTarget is FrameworkElement { Tag: SidebarItem item })
            ViewModel.Library.DeleteCollectionCommand.Execute(item);
    }

    private void OnContentHostSizeChanged(object sender, SizeChangedEventArgs e)
    {
        if (e.NewSize.Width > 0 && e.NewSize.Height > 0)
            ContentClipHost.Clip = new RectangleGeometry(new Rect(0, 0, e.NewSize.Width, e.NewSize.Height), 11, 11);
    }

    private void OnRunningTitleClick(object sender, MouseButtonEventArgs e)
    {
        if (sender is FrameworkElement { DataContext: GameRunState st }) ViewModel.OpenGame(st.Game);
    }

    private void OnSearchFocus(object sender, KeyboardFocusChangedEventArgs e)
    {
        if (ViewModel.CurrentPage != ViewModel.Library) ViewModel.GoHome();
    }

    private void OnSearchKey(object sender, KeyEventArgs e)
    {
        if (e.Key == Key.Escape) { ViewModel.Library.SearchText = ""; Keyboard.ClearFocus(); }
        else if (e.Key == Key.Enter && ViewModel.Library.Filtered.Count == 1) ViewModel.OpenGame(ViewModel.Library.Filtered[0].Game);
    }

    private void OnClearSearch(object sender, RoutedEventArgs e) => ViewModel.Library.SearchText = "";

    private void OnAddClick(object sender, RoutedEventArgs e)
    {
        var m = new ContextMenu { PlacementTarget = AddBtn, Placement = System.Windows.Controls.Primitives.PlacementMode.Bottom };
        var a = new MenuItem { Header = "Добавить папку с игрой…", Icon = new TextBlock { Text = "\uE8F4" } };
        a.Click += (_, _) => ViewModel.AddFolderCommand.Execute(null);
        var b = new MenuItem { Header = "Добавить директорию для сканирования…", Icon = new TextBlock { Text = "\uE8B7" } };
        b.Click += (_, _) => ViewModel.AddLibraryFolderCommand.Execute(null);
        var c = new MenuItem { Header = "Сканировать директории сейчас", Icon = new TextBlock { Text = "\uE72C" } };
        c.Click += (_, _) => ViewModel.ScanCommand.Execute(null);
        m.Items.Add(a); m.Items.Add(b); m.Items.Add(new Separator()); m.Items.Add(c);
        m.IsOpen = true;
    }

    private void OnVndbStatusClick(object sender, MouseButtonEventArgs e)
    {
        if (AppServices.Sync.ReviewCount > 0) VndbUi.ShowReview();
        else VndbUi.OpenAccountSettings();
    }

    private void OnMinimize(object sender, RoutedEventArgs e) => WindowState = WindowState.Minimized;
    private void OnMaximize(object sender, RoutedEventArgs e) => WindowState = WindowState == WindowState.Maximized ? WindowState.Normal : WindowState.Maximized;
    private void OnClose(object sender, RoutedEventArgs e) => Close();

    protected override void OnClosing(CancelEventArgs e)
    {
        if (AppServices.Runtime.HasRunning)
        {
            var r = Dialogs.Dialogs.Choose("Игра ещё запущена",
                "Если закрыть Fluo, игра продолжит работать, но оверлей и масштабирование будут закрыты. Время сессии сохранено и учёт продолжится при следующем запуске Fluo, если игра ещё будет работать.",
                "Отмена", "Закрыть Fluo");
            if (r != 1) { e.Cancel = true; return; }
        }
        AppServices.Settings.Update(s =>
        {
            s.WindowMaximized = WindowState == WindowState.Maximized;
            if (WindowState == WindowState.Normal) { s.WindowWidth = ActualWidth; s.WindowHeight = ActualHeight; }
        });
        _clipboardMonitor.Dispose();
        base.OnClosing(e);
    }
}
