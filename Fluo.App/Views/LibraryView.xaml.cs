using System.ComponentModel;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using Fluo.App.Services;
using Fluo.App.ViewModels;

namespace Fluo.App.Views;

public partial class LibraryView : UserControl
{
    private LibraryViewModel? Vm => DataContext as LibraryViewModel;

    public LibraryView()
    {
        InitializeComponent();
        DataContextChanged += (_, e) =>
        {
            if (e.OldValue is LibraryViewModel o) o.PropertyChanged -= OnVmChanged;
            if (e.NewValue is LibraryViewModel n) { n.PropertyChanged += OnVmChanged; UpdateNothingFound(); }
        };
        // Позиция прокрутки хранится в модели и обновляется при каждой прокрутке пользователем.
        // Представление пересоздаётся при каждом возврате со страницы игры, а фоновые обновления
        // (метаданные, размер на диске, синхронизация) пересобирают список — в обоих случаях возвращаем позицию.
        GridList.AddHandler(ScrollViewer.ScrollChangedEvent, new ScrollChangedEventHandler((_, e) => Track(e, true)));
        RowList.AddHandler(ScrollViewer.ScrollChangedEvent, new ScrollChangedEventHandler((_, e) => Track(e, false)));
        Unloaded += (_, _) => _restoring++;   // при отсоединении ScrollViewer может сообщить нулевую позицию
        Loaded += (_, _) => { _restoring--; RestoreScroll(); };
    }

    // >0 — позицию сейчас восстанавливаем (или представление не на экране): события прокрутки не запоминаем
    private int _restoring = 1;

    private void Track(ScrollChangedEventArgs e, bool grid)
    {
        if (_restoring > 0 || !IsLoaded || Vm == null || e.ExtentHeight <= 0) return;
        if (grid) Vm.SavedGridOffset = e.VerticalOffset; else Vm.SavedListOffset = e.VerticalOffset;
    }

    private void RestoreScroll()
    {
        if (Vm is not { } vm) return;
        double g = vm.SavedGridOffset, l = vm.SavedListOffset;
        if (g <= 0 && l <= 0) return;
        _restoring++;
        int attempts = 0;
        void Step()
        {
            var gs = FindScroll(GridList); var ls = FindScroll(RowList);
            if (g > 0) gs?.ScrollToVerticalOffset(g);
            if (l > 0) ls?.ScrollToVerticalOffset(l);
            // Строки виртуализированы, высота списка уточняется по мере разметки — повторяем, пока позиция не встанет
            bool done = (g <= 0 || gs == null || Math.Abs(gs.VerticalOffset - g) < 1 || gs.ScrollableHeight > 0 && gs.VerticalOffset >= gs.ScrollableHeight - 1 && attempts >= 2)
                     && (l <= 0 || ls == null || !ls.IsVisible || Math.Abs(ls.VerticalOffset - l) < 1);
            if (!done && ++attempts < 8) { Dispatcher.BeginInvoke(Step, System.Windows.Threading.DispatcherPriority.ContextIdle); return; }
            Dispatcher.BeginInvoke(() => _restoring--, System.Windows.Threading.DispatcherPriority.ContextIdle);
        }
        Dispatcher.BeginInvoke(Step, System.Windows.Threading.DispatcherPriority.Loaded);
    }

    private static ScrollViewer? FindScroll(DependencyObject root)
    {
        if (root is ScrollViewer sv) return sv;
        for (int i = 0; i < VisualTreeHelper.GetChildrenCount(root); i++)
            if (FindScroll(VisualTreeHelper.GetChild(root, i)) is { } r) return r;
        return null;
    }

    private void OnVmChanged(object? sender, PropertyChangedEventArgs e)
    {
        if (IsLoaded && Vm is { } library)
        {
            if (e.PropertyName is nameof(LibraryViewModel.SelectedCategory) or nameof(LibraryViewModel.IsGrid))
                Motion.Enter(library.IsGrid ? GridList : RowList, compact: true);
            if (e.PropertyName == nameof(LibraryViewModel.FiltersOpen) && library.FiltersOpen)
                Motion.Enter(FiltersPanel, compact: true);
        }
        if (e.PropertyName is nameof(LibraryViewModel.Filtered) or nameof(LibraryViewModel.IsEmptyLibrary)) UpdateNothingFound();
        if (e.PropertyName is nameof(LibraryViewModel.Rows) or nameof(LibraryViewModel.Filtered) && IsLoaded && Vm != null)
        {
            if (Vm.KeepScroll) RestoreScroll();
            else { Vm.SavedGridOffset = Vm.SavedListOffset = 0; FindScroll(GridList)?.ScrollToVerticalOffset(0); FindScroll(RowList)?.ScrollToVerticalOffset(0); }
        }
    }

    private void UpdateNothingFound()
    {
        if (Vm == null) return;
        NothingFound.Visibility = !Vm.IsEmptyLibrary && Vm.Filtered.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
    }

    private void OnListSizeChanged(object sender, SizeChangedEventArgs e)
    {
        // ширина контента = ширина списка − отступы − полоса прокрутки
        Vm?.SetAvailableWidth(Math.Max(100, e.NewSize.Width - 32 - 14 - 14));
    }

    private void OnCardClick(object sender, MouseButtonEventArgs e)
    {
        // Клик по кнопкам внутри карточки обрабатывается самими кнопками
        if (e.OriginalSource is DependencyObject d && FindParent<Button>(d) != null) return;
        if (sender is FrameworkElement { DataContext: GameItem item }) Vm?.OpenCommand.Execute(item);
    }

    private void OnCardMenu(object sender, ContextMenuEventArgs e)
    {
        if (sender is FrameworkElement { DataContext: GameItem item } fe)
        {
            var menu = GameActions.BuildMenu(item.Game);
            menu.PlacementTarget = fe;
            fe.ContextMenu = menu;
        }
    }

    private static T? FindParent<T>(DependencyObject d) where T : DependencyObject
    {
        while (d != null)
        {
            if (d is T t) return t;
            d = d is Visual or System.Windows.Media.Media3D.Visual3D ? VisualTreeHelper.GetParent(d) : LogicalTreeHelper.GetParent(d);
        }
        return null;
    }

    private void OnClearDeveloper(object sender, RoutedEventArgs e) { if (Vm != null) Vm.DeveloperFilter = null; }
    private void OnClearTranslator(object sender, RoutedEventArgs e) { if (Vm != null) Vm.TranslatorFilter = null; }
    private void OnClearGenreSearch(object sender, RoutedEventArgs e) { if (Vm != null) Vm.GenreSearch = ""; }
    private void OnClearTagSearch(object sender, RoutedEventArgs e) { if (Vm != null) Vm.TagSearch = ""; }

    /// <summary>Надёжная прокрутка жанров и тегов колёсиком мыши независимо от размера окна и вложенных чипов.</summary>
    private void OnFilterScrollWheel(object sender, MouseWheelEventArgs e)
    {
        if (sender is not ScrollViewer sv || sv.ScrollableHeight <= 0) return;
        sv.ScrollToVerticalOffset(Math.Clamp(sv.VerticalOffset - e.Delta * 0.45, 0, sv.ScrollableHeight));
        e.Handled = true;
    }

    private void OnAddFolder(object sender, RoutedEventArgs e) =>
        ((MainWindow)Application.Current.MainWindow).ViewModel.AddFolderCommand.Execute(null);

    private void OnAddRoot(object sender, RoutedEventArgs e) =>
        ((MainWindow)Application.Current.MainWindow).ViewModel.AddLibraryFolderCommand.Execute(null);
}
