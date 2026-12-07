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
        // Представление пересоздаётся при каждом возврате со страницы игры — запоминаем и восстанавливаем прокрутку
        Unloaded += (_, _) =>
        {
            if (Vm == null) return;
            Vm.SavedGridOffset = FindScroll(GridList)?.VerticalOffset ?? 0;
            Vm.SavedListOffset = FindScroll(RowList)?.VerticalOffset ?? 0;
        };
        Loaded += (_, _) =>
        {
            if (Vm is not { } vm || (vm.SavedGridOffset <= 0 && vm.SavedListOffset <= 0)) return;
            double g = vm.SavedGridOffset, l = vm.SavedListOffset;
            void Restore()
            {
                if (g > 0) FindScroll(GridList)?.ScrollToVerticalOffset(g);
                if (l > 0) FindScroll(RowList)?.ScrollToVerticalOffset(l);
            }
            // Строки сетки пересчитываются после SizeChanged — восстанавливаем после того, как разметка устоится
            Dispatcher.BeginInvoke(Restore, System.Windows.Threading.DispatcherPriority.Loaded);
            Dispatcher.BeginInvoke(Restore, System.Windows.Threading.DispatcherPriority.ContextIdle);
        };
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
        if (e.PropertyName is nameof(LibraryViewModel.Filtered) or nameof(LibraryViewModel.IsEmptyLibrary)) UpdateNothingFound();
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

    private void OnAddFolder(object sender, RoutedEventArgs e) =>
        ((MainWindow)Application.Current.MainWindow).ViewModel.AddFolderCommand.Execute(null);

    private void OnAddRoot(object sender, RoutedEventArgs e) =>
        ((MainWindow)Application.Current.MainWindow).ViewModel.AddLibraryFolderCommand.Execute(null);
}
