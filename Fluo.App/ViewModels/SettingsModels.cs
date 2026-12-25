using System.IO;
using CommunityToolkit.Mvvm.ComponentModel;
using CommunityToolkit.Mvvm.Input;
using Fluo.App.Services;
using Fluo.Core.Launch;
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

    public static readonly IReadOnlyList<Opt<LocaleMethod>> LocaleMethods = new[]
    {
        new Opt<LocaleMethod>(LocaleMethod.Off, "Выключена — системная локаль"),
        new Opt<LocaleMethod>(LocaleMethod.Auto, "Автоматически (LE для x86, LR для x64)"),
        new Opt<LocaleMethod>(LocaleMethod.LocaleEmulator, "Locale Emulator (только 32-битные игры)"),
        new Opt<LocaleMethod>(LocaleMethod.LocaleRemulator, "Locale Remulator"),
        new Opt<LocaleMethod>(LocaleMethod.Ntleas, "Ntleas"),
    };

    public static readonly IReadOnlyList<Opt<string>> Locales =
        LocaleEmulation.All.Select(l => new Opt<string>(l.Culture, $"{l.Name} ({l.Culture}, кодовая страница {l.CodePage})")).ToList();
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
    [ObservableProperty] private bool _launchViaSteam;
    [ObservableProperty] private string? _steamInfo;
    public bool IsSteam => _g.SteamAppId != null;
    [ObservableProperty] private LocaleMethod _localeMethod;
    [ObservableProperty] private string _locale = LocaleEmulation.Japanese.Culture;
    public IReadOnlyList<Opt<string>> Locales => Opt.Locales;
    public bool LocaleEnabled => LocaleMethod != LocaleMethod.Off;
    [ObservableProperty] private string? _localeInfo;
    [ObservableProperty] private bool _localeInfoIsWarning;
    public IReadOnlyList<Opt<LocaleMethod>> LocaleMethods => Opt.LocaleMethods;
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
        LocaleMethod = _g.LocaleMethod;
        Locale = LocaleEmulation.Get(_g.Locale).Culture;
        LaunchViaSteam = _g.LaunchViaSteam;
        Engine = _g.Engine ?? "Неизвестно";
        Validate();
        UpdateSteamInfo();
    }

    partial void OnExePathChanged(string? value) => Validate();
    partial void OnLocaleMethodChanged(LocaleMethod value) { OnPropertyChanged(nameof(LocaleEnabled)); UpdateLocaleInfo(); UpdateSteamInfo(); }
    partial void OnLocaleChanged(string value) => UpdateLocaleInfo();
    partial void OnWrapperPathChanged(string? value) { UpdateLocaleInfo(); UpdateSteamInfo(); }
    partial void OnLaunchViaSteamChanged(bool value) => UpdateSteamInfo();
    partial void OnRunAsAdminChanged(bool value) => UpdateSteamInfo();

    /// <summary>Подсказка под «Запускать через Steam»: что произойдёт при нажатии «Играть».</summary>
    private void UpdateSteamInfo()
    {
        if (_g.SteamAppId == null) { SteamInfo = null; return; }
        var app = $"Steam AppID {_g.SteamAppId}. ";
        if (!LaunchViaSteam) { SteamInfo = app + "Игра запускается напрямую, без Steam: время и статус «в игре» на аккаунте Steam не учитываются."; return; }
        if (!Fluo.Core.Library.SteamLibrary.IsAvailable) { SteamInfo = app + "Клиент Steam не найден — игра будет запущена напрямую."; return; }
        if (LocaleMethod != LocaleMethod.Off || !string.IsNullOrWhiteSpace(WrapperPath) || RunAsAdmin)
        {
            SteamInfo = app + "Включены эмуляция локали, программа-обёртка или запуск от администратора — для них игра запускается напрямую, без Steam.";
            return;
        }
        SteamInfo = app + "Fluo запускает игру через Steam, чтобы она отображалась в активности аккаунта. Окно Steam не открывается — только его уведомление о запуске; если Steam закрыт, он стартует свёрнутым в трей. Аргументы запуска передаются игре через Steam.";
    }

    private int _localeCheckVersion;

    /// <summary>Подсказка под выбором локали: разрядность игры и какая программа будет использована (выполняется в фоне).</summary>
    private void UpdateLocaleInfo()
    {
        int ver = ++_localeCheckVersion;
        LocaleInfoIsWarning = false;
        if (LocaleMethod == LocaleMethod.Off) { LocaleInfo = null; return; }
        var exe = ExePath;
        if (string.IsNullOrWhiteSpace(exe)) { LocaleInfo = null; return; }
        if (!string.Equals(Path.GetExtension(exe), ".exe", StringComparison.OrdinalIgnoreCase))
        {
            LocaleInfo = "Эмуляция локали работает только с .exe-файлом игры.";
            LocaleInfoIsWarning = true;
            return;
        }
        var s = AppServices.Settings.Current;
        var paths = new LocaleToolPaths { LocaleEmulator = s.LocaleEmulatorPath, LocaleRemulator = s.LocaleRemulatorPath, Ntleas = s.NtleasPath };
        var spec = LocaleEmulation.Get(Locale);
        var method = LocaleMethod;
        var hasWrapper = !string.IsNullOrWhiteSpace(WrapperPath);
        _ = Task.Run(() =>
        {
            if (!File.Exists(exe)) return;
            var bits = LocaleEmulation.GetBitness(exe);
            string info;
            bool warn = false;
            try
            {
                var l = LocaleEmulation.Build(method, spec, exe, null, paths, dryRun: true);
                info = $"Игра {LocaleEmulation.BitnessName(bits)} — запуск с локалью {spec.Culture} через {l.ToolName}.";
                if (hasWrapper) info += " Программа-обёртка при этом не используется.";
            }
            catch (GameLaunchException ex)
            {
                info = ex.Message.Contains(LocaleEmulation.BitnessName(bits)) ? ex.Message : $"Игра {LocaleEmulation.BitnessName(bits)}. " + ex.Message;
                warn = true;
            }
            System.Windows.Application.Current?.Dispatcher.BeginInvoke(() =>
            {
                if (ver != _localeCheckVersion) return;
                LocaleInfo = info;
                LocaleInfoIsWarning = warn;
            });
        });
    }

    private void Validate()
    {
        ExeWarning = string.IsNullOrWhiteSpace(ExePath) ? "Исполняемый файл не задан."
            : !File.Exists(ExePath) ? "Файл не найден — игра перемещена или удалена? Выберите файл заново." : null;
        UpdateLocaleInfo();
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
            _g.LocaleMethod = LocaleMethod;
            _g.Locale = LocaleEmulation.Get(Locale).Culture;
            _g.LaunchViaSteam = LaunchViaSteam;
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

