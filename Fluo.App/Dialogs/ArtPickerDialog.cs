using System.IO;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Effects;
using System.Windows.Media.Imaging;
using Fluo.App.Services;
using Fluo.Core;
using Fluo.Core.Media;
using Fluo.Core.Models;

namespace Fluo.App.Dialogs;

/// <summary>
/// Окно выбора обложки и баннера из готовых вариантов: VNDB (обложки релизов, скриншоты) и SteamGridDB (Grid / Hero).
/// Открывается двойным щелчком по обложке/баннеру на странице игры или из контекстного меню.
/// </summary>
public sealed class ArtPickerDialog
{
    private readonly Game _g;
    private ArtKind _kind;
    private string _source = "vndb";
    private readonly Dictionary<(ArtKind, string), List<ArtCandidate>> _cache = new();
    private SgdbGame? _sgdbGame;
    private CancellationTokenSource? _cts;
    private static readonly SemaphoreSlim ThumbGate = new(6);

    private readonly WrapPanel _tiles = new();
    private readonly TextBlock _status = new() { TextWrapping = TextWrapping.Wrap };
    private readonly StackPanel _sgdbBar = new() { Orientation = Orientation.Horizontal, Margin = new Thickness(0, 0, 0, 8) };
    private readonly TextBlock _sgdbText = new() { VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(0, 0, 10, 0) };
    private DialogWindow? _win;

    private ArtPickerDialog(Game g, ArtKind kind) { _g = g; _kind = kind; }

    public static void Show(Game g, ArtKind kind) => new ArtPickerDialog(g, kind).Run();

    private static Brush Res(string k) => (Brush)Application.Current.FindResource(k);

    private void Run()
    {
        if (_g.VndbId == null) _source = "sgdb";
        var body = new DockPanel { Width = 940 };

        var top = new StackPanel { Orientation = Orientation.Horizontal, Margin = new Thickness(0, 0, 0, 10) };
        RadioButton Seg(string text, bool isChecked, string group, Action onCheck)
        {
            var rb = new RadioButton { Content = text, GroupName = group, IsChecked = isChecked, Margin = new Thickness(0, 0, 6, 0), Padding = new Thickness(12, 5, 12, 5) };
            if (Application.Current.TryFindResource("ChipRadio") is Style st) rb.Style = st;
            else if (Application.Current.TryFindResource("ChipToggle") is Style st2) rb.Style = st2;
            rb.Checked += (_, _) => onCheck();
            return rb;
        }
        top.Children.Add(Seg("Обложка", _kind == ArtKind.Cover, "kind", () => { _kind = ArtKind.Cover; _ = LoadAsync(); }));
        top.Children.Add(Seg("Баннер", _kind == ArtKind.Banner, "kind", () => { _kind = ArtKind.Banner; _ = LoadAsync(); }));
        top.Children.Add(new Border { Width = 1, Background = Res("LineBrush"), Margin = new Thickness(10, 2, 16, 2) });
        var vndbSeg = Seg("VNDB", _source == "vndb", "src", () => { _source = "vndb"; _ = LoadAsync(); });
        vndbSeg.IsEnabled = _g.VndbId != null;
        if (_g.VndbId == null) vndbSeg.ToolTip = "Игра не связана с VNDB";
        top.Children.Add(vndbSeg);
        top.Children.Add(Seg("SteamGridDB", _source == "sgdb", "src", () => { _source = "sgdb"; _ = LoadAsync(); }));
        DockPanel.SetDock(top, Dock.Top);
        body.Children.Add(top);

        var other = new Button { Content = "Другая игра…", Padding = new Thickness(10, 3, 10, 3) };
        other.Click += async (_, _) => await PickSgdbGameAsync(interactive: true);
        var keyBtn = new Button { Content = "API-ключ…", Padding = new Thickness(10, 3, 10, 3), Margin = new Thickness(6, 0, 0, 0) };
        keyBtn.Click += (_, _) => { if (AskSgdbKey()) { _sgdbGame = null; ClearSgdbCache(); _ = LoadAsync(); } };
        _sgdbBar.Children.Add(_sgdbText);
        _sgdbBar.Children.Add(other);
        _sgdbBar.Children.Add(keyBtn);
        DockPanel.SetDock(_sgdbBar, Dock.Top);
        body.Children.Add(_sgdbBar);

        _status.Foreground = Res("SubTextBrush");
        _status.Margin = new Thickness(0, 0, 0, 8);
        DockPanel.SetDock(_status, Dock.Top);
        body.Children.Add(_status);

        var scroll = new ScrollViewer { Height = 520, VerticalScrollBarVisibility = ScrollBarVisibility.Auto, HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled, Content = _tiles };
        body.Children.Add(scroll);

        var footer = new StackPanel { Orientation = Orientation.Horizontal };
        var fromFile = new Button { Content = "Из файла…", Margin = new Thickness(0, 0, 8, 0) };
        fromFile.Click += (_, _) =>
        {
            if (_kind == ArtKind.Cover) GameActions.ChangeCover(_g); else GameActions.ChangeBanner(_g);
            MarkApplied(null);
        };
        var reset = new Button { Content = "Сбросить к VNDB", ToolTip = "Вернуть обложку/баннер, загруженные из VNDB" };
        reset.Click += async (_, _) =>
        {
            if (_kind == ArtKind.Cover) await GameActions.ResetCoverAsync(_g); else await GameActions.ResetBannerAsync(_g);
            MarkApplied(null);
            AppServices.Toasts.Show(_kind == ArtKind.Cover ? "Обложка сброшена" : "Баннер сброшен", null, ToastKind.Info, seconds: 3);
        };
        footer.Children.Add(fromFile);
        footer.Children.Add(reset);

        _win = new DialogWindow { Heading = "Обложка и баннер — " + _g.DisplayTitle, BodyContent = body, FooterContent = footer };
        _win.AddButton("Готово", 0, "accent", true);
        _win.Loaded += (_, _) => _ = LoadAsync();
        _win.ShowFor();
        _cts?.Cancel();
    }

    private void ClearSgdbCache()
    {
        foreach (var k in _cache.Keys.Where(k => k.Item2 == "sgdb").ToList()) _cache.Remove(k);
    }

    private static bool AskSgdbKey()
    {
        var c = Dialogs.Choose("API-ключ SteamGridDB",
            "SteamGridDB выдаёт бесплатный API-ключ после входа на сайт: Профиль → Preferences → API. " +
            "Ключ хранится на этом компьютере в зашифрованном виде.",
            "Ввести ключ", "Открыть страницу ключа", "Отмена");
        if (c == 1) { Shell.OpenUrl("https://www.steamgriddb.com/profile/preferences/api"); c = 0; }
        if (c != 0) return false;
        var k = Dialogs.Input("API-ключ SteamGridDB", "Вставьте ключ (32 символа). Пустое поле — удалить ключ.", SgdbKeyStore.Key ?? "");
        if (k == null) return false;
        SgdbKeyStore.Key = k;
        return true;
    }

    private async Task<bool> PickSgdbGameAsync(bool interactive)
    {
        var key = SgdbKeyStore.Key;
        if (key == null) return false;
        try
        {
            if (!interactive && _g.SteamAppId is int appId && await ArtSources.SgdbBySteamAsync(key, appId, CancellationToken.None) is { } bySteam)
            { _sgdbGame = bySteam; return true; }
            string term = _g.Meta?.Titles.FirstOrDefault(t => t.Lang == "en")?.Title ?? _g.Meta?.Title ?? _g.DisplayTitle;
            if (interactive)
            {
                var t = Dialogs.Input("Поиск в SteamGridDB", "Название игры (лучше латиницей или как в Steam):", _sgdbGame?.Name ?? term);
                if (string.IsNullOrWhiteSpace(t)) return false;
                term = t;
            }
            var found = await ArtSources.SgdbSearchAsync(key, term, CancellationToken.None);
            if (found.Count == 0 && !interactive && _g.Meta?.AltTitle is { } alt) found = await ArtSources.SgdbSearchAsync(key, alt, CancellationToken.None);
            if (found.Count == 0) { _status.Text = $"В SteamGridDB не найдено: «{term}». Нажмите «Другая игра…» и уточните название."; return false; }
            if (interactive && found.Count > 1)
            {
                var names = found.Take(4).Select(f => f.Name + (f.Year != null ? $" ({f.Year})" : "")).ToArray();
                var idx = Dialogs.Choose("SteamGridDB", "Какая из игр нужна?", names.Append("Отмена").ToArray());
                if (idx < 0 || idx >= names.Length) return false;
                _sgdbGame = found[idx];
            }
            else _sgdbGame = found[0];
            if (interactive) { ClearSgdbCache(); _ = LoadAsync(); }
            return true;
        }
        catch (Exception ex) { _status.Text = "SteamGridDB: " + ex.Message; return false; }
    }

    private async Task LoadAsync()
    {
        _cts?.Cancel();
        var cts = _cts = new CancellationTokenSource();
        _tiles.Children.Clear();
        _sgdbBar.Visibility = _source == "sgdb" ? Visibility.Visible : Visibility.Collapsed;
        List<ArtCandidate>? list = null;
        try
        {
            if (_source == "sgdb")
            {
                if (SgdbKeyStore.Key == null)
                {
                    _sgdbText.Text = "SteamGridDB: нужен бесплатный API-ключ";
                    _status.Text = "Нажмите «API-ключ…», чтобы указать ключ SteamGridDB.";
                    return;
                }
                if (_sgdbGame == null)
                {
                    _status.Text = "Поиск игры в SteamGridDB…";
                    if (!await PickSgdbGameAsync(interactive: false)) { _sgdbText.Text = "SteamGridDB: игра не найдена"; return; }
                    if (cts.IsCancellationRequested) return;
                }
                _sgdbText.Text = $"SteamGridDB: {_sgdbGame!.Name}";
            }
            if (!_cache.TryGetValue((_kind, _source), out list))
            {
                _status.Text = "Загрузка вариантов…";
                list = _source == "vndb"
                    ? await ArtSources.FromVndbAsync(AppServices.Vndb, _g, _kind, cts.Token)
                    : await ArtSources.FromSgdbAsync(SgdbKeyStore.Key!, _sgdbGame!.Id, _kind, cts.Token);
                _cache[(_kind, _source)] = list;
            }
            if (cts.IsCancellationRequested) return;
            _status.Text = list.Count == 0
                ? (_source == "vndb" ? "В VNDB нет подходящих изображений. Попробуйте SteamGridDB." : "В SteamGridDB нет изображений этого типа.")
                : $"Вариантов: {list.Count}. Щёлкните изображение, чтобы применить его как {(_kind == ArtKind.Cover ? "обложку" : "баннер")}.";
            foreach (var c in list) _tiles.Children.Add(Tile(c, cts.Token));
        }
        catch (OperationCanceledException) { }
        catch (Exception ex)
        {
            if (!cts.IsCancellationRequested) _status.Text = "Не удалось загрузить варианты: " + ex.Message;
        }
    }

    private FrameworkElement Tile(ArtCandidate c, CancellationToken ct)
    {
        bool cover = _kind == ArtKind.Cover;
        double w = cover ? 170 : 296, h = cover ? 242 : 110;
        var img = new Image { Stretch = Stretch.UniformToFill, Width = w, Height = h };
        RenderOptions.SetBitmapScalingMode(img, BitmapScalingMode.HighQuality);
        if (c.Nsfw && AppServices.Settings.Current.BlurNsfwCovers) img.Effect = new BlurEffect { Radius = 24 };
        var border = new Border
        {
            Width = w, Height = h, CornerRadius = new CornerRadius(8), Margin = new Thickness(0, 0, 12, 12),
            Background = Res("Panel2Brush"), ClipToBounds = true, Cursor = Cursors.Hand,
            BorderThickness = new Thickness(2), BorderBrush = Brushes.Transparent, Tag = c,
            Child = new Grid { Children = { img } },
        };
        var tip = string.Join("\n", new[] { c.Source, c.Note, c.Width > 0 ? $"{c.Width}×{c.Height}" : null }.Where(x => !string.IsNullOrEmpty(x)));
        border.ToolTip = tip;
        border.MouseEnter += (_, _) => { if (border.BorderBrush != Res("AccentBrush")) border.BorderBrush = Res("LineBrush"); };
        border.MouseLeave += (_, _) => { if (border.BorderBrush != Res("AccentBrush")) border.BorderBrush = Brushes.Transparent; };
        border.MouseLeftButtonUp += async (_, _) => await ApplyAsync(c, border);
        _ = LoadThumbAsync(img, c.Thumb ?? c.Url, (int)w * 2, ct);
        return border;
    }

    private static async Task LoadThumbAsync(Image img, string url, int decodeWidth, CancellationToken ct)
    {
        await ThumbGate.WaitAsync(ct);
        try
        {
            var data = await AppServices.Vndb.Http.GetByteArrayAsync(url, ct);
            var bmp = new BitmapImage();
            bmp.BeginInit();
            bmp.CacheOption = BitmapCacheOption.OnLoad;
            bmp.DecodePixelWidth = decodeWidth;
            bmp.StreamSource = new MemoryStream(data);
            bmp.EndInit();
            bmp.Freeze();
            img.Source = bmp;
        }
        catch (OperationCanceledException) { }
        catch (Exception ex) { Log.Warn("Миниатюра " + url + ": " + ex.Message); }
        finally { ThumbGate.Release(); }
    }

    private bool _applying;

    private async Task ApplyAsync(ArtCandidate c, Border tile)
    {
        if (_applying) return;
        _applying = true;
        var prev = _status.Text;
        _status.Text = "Загрузка изображения…";
        try
        {
            bool cover = _kind == ArtKind.Cover;
            var dir = cover ? AppPaths.CoversDir : AppPaths.BannersDir;
            var baseName = cover ? ImageStore.CoverBase(_g, true) : ImageStore.BannerBase(_g, true);
            var path = await AppServices.Images.DownloadAsync(c.Url, dir, baseName, CancellationToken.None);
            ImageLoader.Invalidate(AppPaths.FromStoragePath(cover ? _g.CoverPath : _g.BannerPath));
            ImageLoader.Invalidate(path);
            if (cover) { _g.CoverPath = AppPaths.ToStoragePath(path); _g.CustomCover = true; }
            else { _g.BannerPath = AppPaths.ToStoragePath(path); _g.CustomBanner = true; }
            AppServices.Library.Save(_g);
            MarkApplied(tile);
            _status.Text = cover ? "Обложка применена." : "Баннер применён.";
        }
        catch (Exception ex)
        {
            _status.Text = prev;
            Dialogs.Error("Не удалось применить изображение", ex.Message);
        }
        finally { _applying = false; }
    }

    private void MarkApplied(Border? tile)
    {
        foreach (var b in _tiles.Children.OfType<Border>()) b.BorderBrush = Brushes.Transparent;
        if (tile != null) tile.BorderBrush = Res("AccentBrush");
    }
}
