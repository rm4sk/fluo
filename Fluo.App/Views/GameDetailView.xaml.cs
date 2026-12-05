using System.Globalization;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Data;
using System.Windows.Input;
using System.Windows.Navigation;
using Fluo.App.Services;
using Fluo.App.ViewModels;

namespace Fluo.App.Views;

public partial class GameDetailView : UserControl
{
    private GameDetailViewModel? Vm => DataContext as GameDetailViewModel;

    public GameDetailView()
    {
        InitializeComponent();
        DataContextChanged += (_, _) => Scroller.ScrollToTop();
    }

    private void OnLink(object sender, RequestNavigateEventArgs e)
    {
        Shell.OpenUrl(e.Uri.ToString());
        e.Handled = true;
    }

    private void OnFavorite(object sender, RoutedEventArgs e)
    {
        if (Vm != null) Vm.IsFavorite = !Vm.IsFavorite;
    }

    private void OnTitleClick(object sender, MouseButtonEventArgs e) => Vm?.RenameCommand.Execute(null);

    private void OnReviewLostFocus(object sender, KeyboardFocusChangedEventArgs e) => Vm?.SaveReviewCommand.Execute(null);

    private void OnVndbNotesLostFocus(object sender, KeyboardFocusChangedEventArgs e) => Vm?.SaveVndbNotesCommand.Execute(null);

    private void OnSyncMore(object sender, RoutedEventArgs e)
    {
        if (Vm == null || sender is not FrameworkElement anchor) return;
        var m = new ContextMenu { PlacementTarget = anchor, Placement = System.Windows.Controls.Primitives.PlacementMode.Bottom };
        MenuItem Item(string header, string icon, Action a)
        {
            var mi = new MenuItem { Header = header, Icon = new TextBlock { Text = icon, FontSize = 13 } };
            mi.Click += (_, _) => a();
            return mi;
        }
        if (Vm.IsRemovedFromVndbList)
            m.Items.Add(Item("Возобновить синхронизацию этой игры", "", () => Vm.ResumeVndbSyncCommand.Execute(null)));
        else
            m.Items.Add(Item("Сверить заново с VNDB", "", () => Vm.ResumeVndbSyncCommand.Execute(null)));
        m.Items.Add(Item("Открыть на VNDB", "", () => Shell.OpenUrl(Vm.Game.VndbUrl)));
        m.Items.Add(new Separator());
        m.Items.Add(Item("Удалить из личного списка VNDB…", "", () => Vm.DeleteFromVndbListCommand.Execute(null)));
        m.IsOpen = true;
    }

    private void OnGenreKey(object sender, KeyEventArgs e)
    {
        if (e.Key != Key.Enter || Vm == null) return;
        if (sender is TextBox tb) tb.GetBindingExpression(TextBox.TextProperty)?.UpdateSource();
        Vm.AddGenreCommand.Execute(null);
    }

    private void OnShotClick(object sender, MouseButtonEventArgs e)
    {
        if (sender is FrameworkElement { DataContext: ScreenshotItem item }) Vm?.ViewScreenshotCommand.Execute(item);
    }

    private void OnShotMenu(object sender, RoutedEventArgs e)
    {
        if (sender is not MenuItem { Tag: string action, DataContext: ScreenshotItem item } || Vm == null) return;
        switch (action)
        {
            case "open": Vm.ViewScreenshotCommand.Execute(item); break;
            case "folder": Vm.ShowScreenshotFileCommand.Execute(item); break;
            case "copy": Vm.CopyScreenshotCommand.Execute(item); break;
            case "banner": Vm.SetScreenshotAsBannerCommand.Execute(item); break;
            case "delete": Vm.DeleteScreenshotCommand.Execute(item); break;
        }
    }
}



