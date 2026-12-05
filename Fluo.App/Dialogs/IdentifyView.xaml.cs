using System.IO;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using Fluo.App.Services;
using Fluo.Core.Library;
using Fluo.Core.Models;
using Fluo.Core.Vndb;

namespace Fluo.App.Dialogs;

public sealed class CandidateRow
{
    public VnCandidate C { get; init; } = null!;
    public string Id => C.Id;
    public string Title => C.Title;
    public string? AltTitle => C.AltTitle;
    public string Year => C.Year ?? "—";
    public string DevelopersText => C.Developers.Count > 0 ? string.Join(", ", C.Developers.Take(2)) : "разработчик неизвестен";
    public string ScoreText => C.ScoreText;
    /// <summary>Миниатюры откровенных обложек не показываются при включённом размытии.</summary>
    public string? ImageUrl => C.ImageSexual >= 1 && AppServices.Settings.Current.BlurNsfwCovers ? null : C.ImageUrl;
}

/// <summary>Поиск игры в VNDB: автоматический по имени папки, ручной по названию или ID.</summary>
public partial class IdentifyView : UserControl
{
    private readonly Game _game;
    private CancellationTokenSource? _cts;
    public VnCandidate? Selected => (Results.SelectedItem as CandidateRow)?.C;
    public event Action? Confirmed;

    public IdentifyView(Game game)
    {
        InitializeComponent();
        _game = game;
        var folder = Path.GetFileName(game.FolderPath.TrimEnd('\\'));
        Info.Text = $"Папка: {folder}" + (game.VndbId != null ? $"\nТекущая привязка: {game.VndbId} — {game.Meta?.Title}" : "") +
                    "\nВыберите подходящую визуальную новеллу или найдите её по названию / ID VNDB.";
        Query.Text = TitleMatcher.CleanFolderName(folder);
        Loaded += async (_, _) => await RunAsync(auto: true);
    }

    private async Task RunAsync(bool auto)
    {
        _cts?.Cancel();
        _cts = new CancellationTokenSource();
        var ct = _cts.Token;
        Busy.Visibility = Visibility.Visible;
        Error.Visibility = Visibility.Collapsed;
        Empty.Visibility = Visibility.Collapsed;
        try
        {
            List<VnCandidate> list = auto
                ? await AppServices.Metadata.FindCandidatesForFolderAsync(_game, ct)
                : await AppServices.Metadata.SearchAsync(Query.Text.Trim(), Path.GetFileName(_game.FolderPath), ct);
            if (ct.IsCancellationRequested) return;
            Results.ItemsSource = list.Select(c => new CandidateRow { C = c }).ToList();
            if (list.Count > 0) Results.SelectedIndex = 0;
            Empty.Visibility = list.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
        }
        catch (OperationCanceledException) { }
        catch (VndbException ex)
        {
            Error.Text = ex.IsNetworkError ? "Нет подключения к VNDB. Проверьте интернет и попробуйте снова." : ex.Message;
            Error.Visibility = Visibility.Visible;
        }
        finally
        {
            if (!ct.IsCancellationRequested) Busy.Visibility = Visibility.Collapsed;
        }
    }

    private async void OnSearch(object sender, RoutedEventArgs e)
    {
        if (!string.IsNullOrWhiteSpace(Query.Text)) await RunAsync(auto: false);
    }

    private async void OnQueryKey(object sender, KeyEventArgs e)
    {
        if (e.Key == Key.Enter) { e.Handled = true; await RunAsync(auto: false); }
    }

    private void OnDouble(object sender, MouseButtonEventArgs e)
    {
        if (Selected != null) Confirmed?.Invoke();
    }
}

/// <summary>Диалог привязки игры к VNDB.</summary>
public sealed class IdentifyDialog
{
    private readonly Game _game;
    public IdentifyDialog(Game g) => _game = g;

    public void ShowFor()
    {
        var view = new IdentifyView(_game);
        var d = new DialogWindow { Heading = "Определение игры — VNDB", BodyContent = view };
        if (_game.VndbId != null)
        {
            var unlink = new Button { Content = "Отвязать от VNDB", Style = (Style)Application.Current.FindResource("GhostButton") };
            unlink.Click += (_, _) =>
            {
                AppServices.Metadata.Unlink(_game);
                AppServices.Library.NotifyUpdated(_game);
                d.DialogResult = false;
            };
            d.FooterContent = unlink;
        }
        else
        {
            var skip = new Button { Content = "Не связывать с VNDB", Style = (Style)Application.Current.FindResource("GhostButton") };
            skip.Click += (_, _) =>
            {
                _game.IdentifyState = IdentifyState.Manual;
                AppServices.Library.Save(_game);
                d.DialogResult = false;
            };
            d.FooterContent = skip;
        }
        d.AddButton("Отмена", -1);
        var ok = d.AddButton("Привязать", 1, "accent", true);
        view.Confirmed += () => d.DialogResult = true;
        var keepTitle = false;
        if (d.ShowFor() != 1 && d.DialogResult != true) return;
        var sel = view.Selected;
        if (sel == null) return;
        _ = LinkAsync(sel.Id, keepTitle);
    }

    private async Task LinkAsync(string id, bool keepTitle)
    {
        try
        {
            AppServices.Toasts.Show("Загрузка данных VNDB…", _game.DisplayTitle, ToastKind.Info, seconds: 2);
            await AppServices.Metadata.LinkAsync(_game, id, CancellationToken.None, keepTitle);
            AppServices.Library.NotifyUpdated(_game);
            AppServices.Toasts.Show("Игра определена", $"{_game.DisplayTitle} ({id})", ToastKind.Success);
        }
        catch (VndbException ex)
        {
            AppServices.Toasts.Show("Ошибка VNDB", ex.Message, ToastKind.Error);
        }
    }
}
