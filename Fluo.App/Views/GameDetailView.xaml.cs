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

    // ---- Обложка и баннер: двойной щелчок — окно выбора, правая кнопка — меню ----
    private void OnCoverMouseDown(object sender, MouseButtonEventArgs e)
    {
        if (e.ClickCount != 2 || Vm == null) return;
        e.Handled = true;
        Vm.PickArtCommand.Execute("cover");
    }

    private void OnBannerMouseDown(object sender, MouseButtonEventArgs e)
    {
        // только по свободной области баннера (не по кнопкам, названию и обложке)
        if (e.ClickCount != 2 || Vm == null) return;
        if (e.OriginalSource is not FrameworkElement fe || !(ReferenceEquals(fe, sender) || ReferenceEquals(fe.Parent, sender))) return;
        e.Handled = true;
        Vm.PickArtCommand.Execute("banner");
    }

    private void OnCoverMenu(object sender, ContextMenuEventArgs e) => BuildArtMenu((FrameworkElement)sender, cover: true);

    private void OnBannerMenu(object sender, ContextMenuEventArgs e)
    {
        if (e.OriginalSource is DependencyObject d && (FindAncestor<System.Windows.Controls.Primitives.ButtonBase>(d) != null || FindAncestor<TextBox>(d) != null)) { e.Handled = true; return; }
        BuildArtMenu((FrameworkElement)sender, cover: false);
    }

    private void BuildArtMenu(FrameworkElement fe, bool cover)
    {
        if (Vm == null) return;
        var m = new ContextMenu();
        void Add(string header, Action a) { var mi = new MenuItem { Header = header }; mi.Click += (_, _) => a(); m.Items.Add(mi); }
        if (cover)
        {
            Add("Выбрать обложку (VNDB / SteamGridDB)…", () => Vm.PickArtCommand.Execute("cover"));
            Add("Обложка из файла…", () => Vm.ChangeCoverCommand.Execute(null));
            Add("Вернуть обложку VNDB", () => Vm.ResetCoverCommand.Execute(null));
        }
        else
        {
            Add("Выбрать баннер (VNDB / SteamGridDB)…", () => Vm.PickArtCommand.Execute("banner"));
            Add("Баннер из файла…", () => Vm.ChangeBannerCommand.Execute(null));
            Add("Вернуть баннер по умолчанию", () => Vm.ResetBannerCommand.Execute(null));
        }
        fe.ContextMenu = m;
    }

    private static T? FindAncestor<T>(DependencyObject? d) where T : DependencyObject
    {
        while (d != null)
        {
            if (d is T t) return t;
            d = d is System.Windows.Media.Visual ? System.Windows.Media.VisualTreeHelper.GetParent(d) : LogicalTreeHelper.GetParent(d);
        }
        return null;
    }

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



