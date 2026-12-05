using System.ComponentModel;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using Fluo.App.Services;
using Fluo.App.ViewModels;

namespace Fluo.App;

public partial class MainWindow : Window
{
    public MainViewModel ViewModel { get; }

    public MainWindow()
    {
        InitializeComponent();
        ViewModel = new MainViewModel();
        DataContext = ViewModel;
        var s = AppServices.Settings.Current;
        Width = Math.Max(MinWidth, s.WindowWidth);
        Height = Math.Max(MinHeight, s.WindowHeight);
        WindowStartupLocation = WindowStartupLocation.CenterScreen;
        if (s.WindowMaximized) WindowState = WindowState.Maximized;
        SourceInitialized += (_, _) => ThemeManager.ApplyTitleBar(this);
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
        PreviewKeyDown += OnPreviewKey;
    }

    private void UpdateStatusRight()
    {
        var games = AppServices.Library.Games;
        var hours = games.Sum(g => g.TotalSeconds) / 3600.0;
        StatusRight.Text = $"{games.Count} {Format.Plural(games.Count, "игра", "игры", "игр")} · {hours:0.#} ч в играх" + (Fluo.Core.AppPaths.IsPortable ? " · portable" : "");
    }

    private void OnVmChanged(object? sender, PropertyChangedEventArgs e)
    {
        if (e.PropertyName == nameof(MainViewModel.ActiveTab))
        {
            NavLib.IsChecked = ViewModel.ActiveTab == "library";
            NavStats.IsChecked = ViewModel.ActiveTab == "stats";
            NavSettings.IsChecked = ViewModel.ActiveTab == "settings";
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
        else if (e.Key == Key.Back && Keyboard.Modifiers == ModifierKeys.Alt || e.Key == Key.BrowserBack) { ViewModel.GoBackCommand.Execute(null); e.Handled = true; }
        else if (e.Key == Key.F5) { ViewModel.ScanCommand.Execute(null); e.Handled = true; }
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

    private void OnFiltersClick(object sender, RoutedEventArgs e)
    {
        if (ViewModel.CurrentPage != ViewModel.Library) ViewModel.GoHome();
        ViewModel.Library.FiltersOpen = !ViewModel.Library.FiltersOpen;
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
        base.OnClosing(e);
    }
}
