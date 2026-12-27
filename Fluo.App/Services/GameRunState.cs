using System.Collections.ObjectModel;
using CommunityToolkit.Mvvm.ComponentModel;
using CommunityToolkit.Mvvm.Input;
using Fluo.Core.Launch;
using Fluo.Core.Models;

namespace Fluo.App.Services;

public sealed class AlgorithmOption
{
    public string Id { get; init; } = "";
    public string Name { get; init; } = "";
    public string Description { get; init; } = "";
    public bool Available { get; init; } = true;
    public override string ToString() => Name;
}

/// <summary>Состояние одной запущенной игры: оверлей, масштабирование, показатели FPS. DataContext оверлея.</summary>
public sealed partial class GameRunState : ObservableObject
{
    public GameSession Session { get; }
    public Game Game => Session.Game;
    public GameRuntime Runtime { get; }

    public GameRunState(GameSession session, GameRuntime runtime, UpscaleProfile profile)
    {
        Session = session;
        Runtime = runtime;
        _profile = profile;
        Settings = profile.Settings.Clone();
        _selectedAlgorithm = Settings.Algorithm;
        _sharpness = Settings.Sharpness;
        _scaleMode = Settings.ScaleMode;
        _isPinned = !AppServices.Settings.Current.OverlayAutoHide;
        _showFps = AppServices.Settings.Current.OverlayShowFps;
        _overlayOpacity = Settings.OverlayOpacity;
    }

    /// <summary>Рабочая копия настроек масштабирования на эту сессию.</summary>
    public UpscaleSettings Settings { get; private set; }

    public ObservableCollection<AlgorithmOption> Algorithms => Runtime.AlgorithmOptions;
    public List<UpscaleProfile> Profiles => AppServices.Profiles.All().Where(p => p.GameId == null || p.GameId == Game.Id).ToList();

    [ObservableProperty] private UpscaleProfile _profile;
    [ObservableProperty] private bool _isUpscaling;
    [ObservableProperty] private bool _isUpscaleStarting;
    [ObservableProperty] private bool _isPaused;
    [ObservableProperty] private bool _isPinned;
    [ObservableProperty] private bool _showFps;
    [ObservableProperty] private bool _overlayHiddenByUser;
    [ObservableProperty] private string _selectedAlgorithm;
    [ObservableProperty] private double _sharpness;
    [ObservableProperty] private string _scaleMode;
    [ObservableProperty] private double _overlayOpacity;
    [ObservableProperty] private string _fpsText = "";
    [ObservableProperty] private string _fpsTooltip = "";
    [ObservableProperty] private string? _statusText;
    [ObservableProperty] private bool _hasWindow;
    [ObservableProperty] private string _elapsedText = "";
    [ObservableProperty] private string _readingText = "";
    [ObservableProperty] private int _monitorHz;
    [ObservableProperty] private string _scaleInfo = "";

    /// <summary>Экранная область масштабированного изображения (физические пиксели), если масштабирование активно.</summary>
    public Fluo.Core.Native.Win32.RECT? DstRect { get; set; }

    public string AlgorithmName => UpscaleAlgorithms.NameOf(SelectedAlgorithm);
    public bool IsFsr => SelectedAlgorithm == "fsr";

    partial void OnSelectedAlgorithmChanged(string value)
    {
        Settings.Algorithm = value;
        OnPropertyChanged(nameof(AlgorithmName));
        OnPropertyChanged(nameof(IsFsr));
        Runtime.ApplySettingsLive(this);
    }

    partial void OnSharpnessChanged(double value)
    {
        Settings.Sharpness = Math.Round(value, 2);
        Runtime.ApplySettingsLive(this);
    }

    partial void OnScaleModeChanged(string value)
    {
        Settings.ScaleMode = value;
        Runtime.ApplySettingsLive(this);
    }

    partial void OnOverlayOpacityChanged(double value) => Settings.OverlayOpacity = value;

    partial void OnProfileChanged(UpscaleProfile value)
    {
        if (value == null) return;
        Settings = value.Settings.Clone();
        _selectedAlgorithm = Settings.Algorithm;
        _sharpness = Settings.Sharpness;
        _scaleMode = Settings.ScaleMode;
        OnPropertyChanged(nameof(SelectedAlgorithm));
        OnPropertyChanged(nameof(Sharpness));
        OnPropertyChanged(nameof(ScaleMode));
        OnPropertyChanged(nameof(AlgorithmName));
        OnPropertyChanged(nameof(IsFsr));
        OverlayOpacity = Settings.OverlayOpacity;
        Runtime.ApplySettingsLive(this);
        Runtime.ApplyHotkeys();
    }

    [RelayCommand] private void ToggleUpscale() => Runtime.ToggleUpscale(this);
    [RelayCommand] private Task Screenshot() => Runtime.TakeScreenshotAsync(this, "overlay");
    [RelayCommand] private void Minimize() => Runtime.Minimize(this);
    [RelayCommand] private void Restore() => Runtime.Restore(this);
    [RelayCommand] private Task CloseGame() => Runtime.CloseGameAsync(this);
    [RelayCommand] private void TogglePin() => IsPinned = !IsPinned;
    [RelayCommand] private void ToggleFps() => ShowFps = !ShowFps;
    [RelayCommand] private void HideOverlay() => Runtime.SetOverlayHidden(this, true);
    [RelayCommand] private void PickWindow() => Runtime.PickWindowManually(this);
    [RelayCommand] private void OpenSettings() => Runtime.OpenGameInLauncher(this);

    [RelayCommand]
    private void SaveForGame()
    {
        Profile = AppServices.Profiles.SaveIndividual(Game, Settings);
        AppServices.Toasts.Show("Профиль сохранён", $"Настройки масштабирования будут применяться к «{Game.DisplayTitle}» автоматически.", ToastKind.Success);
    }
}

