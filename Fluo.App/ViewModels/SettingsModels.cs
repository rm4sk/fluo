using System.IO;
using CommunityToolkit.Mvvm.ComponentModel;
using CommunityToolkit.Mvvm.Input;
using Fluo.App.Services;
using Fluo.Core.Library;
using Fluo.Core.Models;

namespace Fluo.App.ViewModels;

/// <summary>Вариант выбора для ComboBox (кортежи не поддерживают привязку WPF).</summary>
public sealed record Opt<T>(T Id, string Name)
{
    public override string ToString() => Name;
}

public static class Opt
{
    public static readonly IReadOnlyList<Opt<OverlayPosition>> OverlayPositions = new[]
    {
        new Opt<OverlayPosition>(OverlayPosition.TopCenter, "Сверху по центру"), new Opt<OverlayPosition>(OverlayPosition.TopLeft, "Сверху слева"),
        new Opt<OverlayPosition>(OverlayPosition.TopRight, "Сверху справа"), new Opt<OverlayPosition>(OverlayPosition.BottomCenter, "Снизу по центру"),
        new Opt<OverlayPosition>(OverlayPosition.Custom, "Как перемещено вручную"),
    };
}

/// <summary>Редактор настроек запуска игры (вкладка «Настройки» на странице игры).</summary>
public sealed partial class LaunchSettingsModel : ObservableObject
{
    private readonly Game _g;

    [ObservableProperty] private string? _exePath;
    [ObservableProperty] private string? _workingDir;
    [ObservableProperty] private string? _args;
    [ObservableProperty] private bool _runAsAdmin;
    [ObservableProperty] private string? _wrapperPath;
    [ObservableProperty] private string? _wrapperArgs;
    [ObservableProperty] private string? _extraProcesses;
    [ObservableProperty] private List<ExeCandidate> _candidates = new();
    [ObservableProperty] private string _engine = "";
    [ObservableProperty] private string? _exeWarning;

    public LaunchSettingsModel(Game g)
    {
        _g = g;
        Reset();
    }

    private void Reset()
    {
        ExePath = _g.ResolveExe();
        WorkingDir = _g.WorkingDir;
        Args = _g.LaunchArgs;
        RunAsAdmin = _g.RunAsAdmin;
        WrapperPath = _g.WrapperPath;
        WrapperArgs = _g.WrapperArgs;
        ExtraProcesses = _g.ExtraProcessNames;
        Engine = _g.Engine ?? "Неизвестно";
        Validate();
    }

    partial void OnExePathChanged(string? value) => Validate();

    private void Validate()
    {
        ExeWarning = string.IsNullOrWhiteSpace(ExePath) ? "Исполняемый файл не задан."
            : !File.Exists(ExePath) ? "Файл не найден — игра перемещена или удалена? Выберите файл заново." : null;
    }

    [RelayCommand]
    private void Detect()
    {
        if (!Directory.Exists(_g.FolderPath)) { AppServices.Toasts.Show("Папка игры не найдена", _g.FolderPath, ToastKind.Warning); return; }
        var det = ExecutableDetector.Detect(_g.FolderPath, AppServices.Settings.Current.ScanDepth);
        Candidates = det.Candidates;
        Engine = det.Engine;
        if (det.Candidates.Count == 0) AppServices.Toasts.Show("Исполняемые файлы не найдены", null, ToastKind.Warning);
    }

    [RelayCommand]
    private void UseCandidate(ExeCandidate c) => ExePath = c.FullPath;

    [RelayCommand]
    private void BrowseExe()
    {
        var f = Dialogs.Dialogs.PickFile("Исполняемый файл игры", "Программы|*.exe;*.bat;*.cmd;*.lnk|Все файлы|*.*", Directory.Exists(_g.FolderPath) ? _g.FolderPath : null);
        if (f != null) ExePath = f;
    }

    [RelayCommand]
    private void BrowseWorkingDir()
    {
        var f = Dialogs.Dialogs.PickFolder("Рабочая директория", _g.FolderPath);
        if (f != null) WorkingDir = f;
    }

    [RelayCommand]
    private void BrowseWrapper()
    {
        var f = Dialogs.Dialogs.PickFile("Программа-обёртка (например, LEProc.exe)", "Программы|*.exe|Все файлы|*.*");
        if (f != null) WrapperPath = f;
    }

    [RelayCommand]
    private void Save()
    {
        string? Rel(string? p)
        {
            if (string.IsNullOrWhiteSpace(p)) return null;
            var full = Path.GetFullPath(p);
            var root = Path.GetFullPath(_g.FolderPath).TrimEnd('\\') + "\\";
            return full.StartsWith(root, StringComparison.OrdinalIgnoreCase) ? full[root.Length..] : full;
        }
        try
        {
            _g.ExePath = Rel(ExePath);
            _g.WorkingDir = Rel(WorkingDir);
            _g.LaunchArgs = string.IsNullOrWhiteSpace(Args) ? null : Args!.Trim();
            _g.RunAsAdmin = RunAsAdmin;
            _g.WrapperPath = string.IsNullOrWhiteSpace(WrapperPath) ? null : WrapperPath!.Trim();
            _g.WrapperArgs = string.IsNullOrWhiteSpace(WrapperArgs) ? null : WrapperArgs!.Trim();
            _g.ExtraProcessNames = string.IsNullOrWhiteSpace(ExtraProcesses) ? null : ExtraProcesses!.Trim();
            _g.Engine = Engine;
            var exe = _g.ResolveExe();
            if (exe != null && File.Exists(exe)) _g.ExeSize = new FileInfo(exe).Length;
            _g.Fingerprint = ExecutableDetector.Fingerprint(_g.FolderPath, _g.ExePath, _g.ExeSize);
            AppServices.Library.Save(_g);
            AppServices.Toasts.Show("Настройки запуска сохранены", null, ToastKind.Success, seconds: 2);
        }
        catch (Exception ex) { Dialogs.Dialogs.Error("Ошибка", ex.Message); }
    }

    [RelayCommand] private void Revert() => Reset();
}

/// <summary>Редактор профиля масштабирования игры (вкладка «Upscaler»).</summary>
public sealed partial class UpscaleSettingsModel : ObservableObject
{
    private readonly Game _g;

    public UpscaleSettingsModel(Game g)
    {
        _g = g;
        Load();
    }

    public List<UpscaleProfile> Profiles { get; private set; } = new();
    [ObservableProperty] private UpscaleProfile? _selectedProfile;
    [ObservableProperty] private bool _isIndividual;
    [ObservableProperty] private UpscaleSettings _edit = new();

    public IReadOnlyList<AlgorithmOption> Algorithms => AppServices.Runtime.AlgorithmOptions;
    public IReadOnlyList<Opt<string>> ScaleModes { get; } = UpscaleAlgorithms.ScaleModes.Select(x => new Opt<string>(x.Id, x.Name)).ToList();
    public IReadOnlyList<Opt<string>> CaptureMethods { get; } = UpscaleAlgorithms.CaptureMethods.Select(x => new Opt<string>(x.Id, x.Name)).ToList();
    public IReadOnlyList<Opt<OverlayPosition>> OverlayPositions { get; } = Opt.OverlayPositions;

    private void Load()
    {
        Profiles = AppServices.Profiles.All().Where(p => p.GameId == null || p.GameId == _g.Id).ToList();
        OnPropertyChanged(nameof(Profiles));
        var eff = AppServices.Profiles.ForGame(_g);
        _selectedProfile = Profiles.FirstOrDefault(p => p.Id == eff.Id);
        OnPropertyChanged(nameof(SelectedProfile));
        IsIndividual = eff.GameId == _g.Id;
        Edit = eff.Settings.Clone();
    }

    public string ProfileHint => IsIndividual
        ? "Используется индивидуальный профиль этой игры. Изменения в оверлее сохраняются в него автоматически."
        : $"Используется общий профиль «{SelectedProfile?.Name}». Чтобы настроить масштабирование только для этой игры, сохраните индивидуальный профиль.";

    partial void OnSelectedProfileChanged(UpscaleProfile? value)
    {
        if (value == null) return;
        AppServices.Profiles.Assign(_g, value);
        IsIndividual = value.GameId == _g.Id;
        Edit = value.Settings.Clone();
        OnPropertyChanged(nameof(ProfileHint));
    }

    [RelayCommand]
    private void SaveIndividual()
    {
        AppServices.Profiles.SaveIndividual(_g, Edit);
        Load();
        OnPropertyChanged(nameof(ProfileHint));
        AppServices.Toasts.Show("Индивидуальный профиль сохранён", "Он будет применяться автоматически при запуске этой игры.", ToastKind.Success);
    }

    [RelayCommand]
    private void SaveToSelected()
    {
        if (SelectedProfile == null) return;
        if (SelectedProfile.IsBuiltin)
        {
            SaveIndividual();
            return;
        }
        SelectedProfile.Settings = Edit.Clone();
        AppServices.Profiles.Save(SelectedProfile);
        AppServices.Toasts.Show("Профиль сохранён", SelectedProfile.Name, ToastKind.Success, seconds: 2);
    }

    [RelayCommand]
    private void UseDefault()
    {
        var own = AppServices.Profiles.IndividualFor(_g);
        if (own != null && !Dialogs.Dialogs.Confirm("Сбросить профиль", "Удалить индивидуальный профиль этой игры и использовать профиль по умолчанию?", "Сбросить")) return;
        if (own != null) AppServices.Profiles.Delete(own);
        AppServices.Profiles.Assign(_g, null);
        Load();
        OnPropertyChanged(nameof(ProfileHint));
    }
}

