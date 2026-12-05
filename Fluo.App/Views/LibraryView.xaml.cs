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

    private void OnAddFolder(object sender, RoutedEventArgs e) =>
        ((MainWindow)Application.Current.MainWindow).ViewModel.AddFolderCommand.Execute(null);

    private void OnAddRoot(object sender, RoutedEventArgs e) =>
        ((MainWindow)Application.Current.MainWindow).ViewModel.AddLibraryFolderCommand.Execute(null);
}
