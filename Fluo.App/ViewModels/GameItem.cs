using System.Windows.Media.Imaging;
using CommunityToolkit.Mvvm.ComponentModel;
using Fluo.App.Services;
using Fluo.Core;
using Fluo.Core.Models;
using Fluo.Core.Stats;

namespace Fluo.App.ViewModels;

/// <summary>Элемент библиотеки (обложка в сетке / строка в списке).</summary>
public sealed partial class GameItem : ObservableObject
{
    public Game Game { get; }
    private BitmapSource? _cover;
    private bool _coverLoading;
    private string? _coverLoadedFrom;

    public GameItem(Game g) => Game = g;

    public long Id => Game.Id;
    public string Title => Game.DisplayTitle;
    public string Initials
    {
        get
        {
            var words = Title.Split(new[] { ' ', '-', ':' }, StringSplitOptions.RemoveEmptyEntries);
            return string.Concat(words.Take(2).Select(w => char.ToUpperInvariant(w[0])));
        }
    }

    public string Developer => Game.Meta?.Developers.FirstOrDefault() ?? "";
    public string YearText => Game.Year?.ToString() ?? "";
    public string Subtitle => string.Join(" · ", new[] { Developer, YearText }.Where(s => s.Length > 0));
    public string PlaytimeText => Game.TotalSeconds > 0 ? Format.HoursShort(Game.TotalSeconds) : "";
    public string PlaytimeFull => Format.Duration(Game.TotalSeconds);
    public string StatusText => StatisticsService.StatusName(Game.Status);
    public GameStatus Status => Game.Status;
    public bool IsFavorite => Game.Favorite;
    public bool IsMissing => Game.IsMissing;
    public bool HasVndb => Game.VndbId != null;
    public string VndbUrl => Game.VndbUrl;
    public bool IsSteam => Game.SteamAppId != null;
    public bool SteamAvailable => Fluo.Core.Library.SteamLibrary.IsAvailable;
    public string SteamToolTip => SteamAvailable ? "Открыть игру в библиотеке Steam" : "Игра из Steam (клиент Steam не установлен)";
    public bool NeedsReview => Game.VndbId == null && Game.IdentifyState is IdentifyState.Pending or IdentifyState.NotFound;
    public bool IsRunning => AppServices.Sessions.IsRunning(Game.Id);
    public string LastPlayedText => Game.LastPlayedUtc == null ? "—" : Format.RelativeDate(Game.LastPlayedUtc);
    public string VndbRatingText => Game.Meta?.Rating10 is double r ? r.ToString("0.00") : "—";
    public string UserRatingText => Game.UserRating is double r ? r.ToString("0.0", Format.Ru) : "—";
    public bool HasUserRating => Game.UserRating.HasValue;
    public bool IsNsfw => AppServices.Settings.Current.BlurNsfwCovers && !Game.CustomCover && (Game.Meta?.ImageSexual ?? 0) >= 1.0;
    public string Engine => Game.Engine ?? "";

    public BitmapSource? Cover
    {
        get
        {
            var path = AppPaths.FromStoragePath(Game.CoverPath);
            if (path != _coverLoadedFrom) { _cover = null; _coverLoadedFrom = null; }
            if (_cover == null && !_coverLoading && path != null) _ = LoadCoverAsync(path);
            return _cover;
        }
    }

    public bool HasCover => Game.CoverPath != null;

    private async Task LoadCoverAsync(string path)
    {
        _coverLoading = true;
        try
        {
            var bmp = await ImageLoader.LoadAsync(path, 360);
            _cover = bmp;
            _coverLoadedFrom = path;
            OnPropertyChanged(nameof(Cover));
        }
        finally { _coverLoading = false; }
    }

    /// <summary>Обновить все привязки (после изменения игры).</summary>
    public void Refresh(bool reloadCover = false)
    {
        if (reloadCover)
        {
            ImageLoader.Invalidate(AppPaths.FromStoragePath(Game.CoverPath));
            _cover = null;
            _coverLoadedFrom = null;
        }
        OnPropertyChanged(string.Empty);
    }
}

/// <summary>Строка сетки обложек (для виртуализации большой библиотеки).</summary>
public sealed class GameRow
{
    public List<GameItem> Items { get; init; } = new();
}
