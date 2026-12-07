using CommunityToolkit.Mvvm.ComponentModel;
using CommunityToolkit.Mvvm.Input;
using Fluo.App.Services;
using Fluo.Core;
using Fluo.Core.Updates;

namespace Fluo.App.ViewModels;

/// <summary>Раздел «Обновления»: проверка новых версий в GitHub Releases.</summary>
public sealed partial class SettingsViewModel
{
    public bool CheckUpdatesOnStartup { get => S.CheckUpdatesOnStartup; set => Set(S.CheckUpdatesOnStartup, value, s => s.CheckUpdatesOnStartup = value); }
    public bool AutoInstallUpdates { get => S.AutoInstallUpdates; set => Set(S.AutoInstallUpdates, value, s => s.AutoInstallUpdates = value); }

    [ObservableProperty] private bool _isDownloadingUpdate;
    [ObservableProperty] private string _downloadUpdateText = "Скачать и установить";

    public string CurrentVersionText => "Установлена версия " + UpdateService.CurrentVersion.ToString(3);
    public bool UpdatesConfigured => !string.IsNullOrWhiteSpace(UpdateService.GitHubRepo);

    [ObservableProperty] private bool _isCheckingUpdates;
    [ObservableProperty] private string _updateStatus = LastCheckText();
    [ObservableProperty] private UpdateInfo? _availableUpdate;

    public string AvailableUpdateTitle => AvailableUpdate == null ? "" :
        $"Доступна версия {AvailableUpdate.Version.ToString(3)}" +
        (AvailableUpdate.PublishedUtc is { } d ? $" · {d.ToLocalTime():d MMMM yyyy}" : "");
    public string AvailableUpdateNotes => AvailableUpdate?.Notes is { Length: > 0 } n ? (n.Length > 1500 ? n[..1500] + "…" : n) : "";

    partial void OnAvailableUpdateChanged(UpdateInfo? value)
    {
        OnPropertyChanged(nameof(AvailableUpdateTitle));
        OnPropertyChanged(nameof(AvailableUpdateNotes));
    }

    private static string LastCheckText()
    {
        if (string.IsNullOrWhiteSpace(UpdateService.GitHubRepo)) return "Репозиторий обновлений не настроен в этой сборке.";
        var last = AppServices.Settings.Current.LastUpdateCheckUtc;
        return last == null ? "Проверка ещё не выполнялась." : $"Последняя проверка: {last.Value.ToLocalTime():g}";
    }

    [RelayCommand]
    private async Task CheckUpdatesAsync()
    {
        if (IsCheckingUpdates) return;
        IsCheckingUpdates = true;
        UpdateStatus = "Проверка…";
        try
        {
            var r = await UpdateService.CheckAsync();
            if (r.Status is UpdateCheckStatus.UpToDate or UpdateCheckStatus.UpdateAvailable or UpdateCheckStatus.NoReleases)
                AppServices.Settings.Update(s => s.LastUpdateCheckUtc = DateTime.UtcNow);
            AvailableUpdate = r.Status == UpdateCheckStatus.UpdateAvailable ? r.Update : null;
            UpdateStatus = r.Status switch
            {
                UpdateCheckStatus.UpToDate => $"У вас последняя версия ({UpdateService.CurrentVersion.ToString(3)}).",
                UpdateCheckStatus.UpdateAvailable => "Найдена новая версия.",
                UpdateCheckStatus.NoReleases => "В репозитории пока нет опубликованных релизов.",
                UpdateCheckStatus.NotConfigured => "Репозиторий обновлений не настроен в этой сборке.",
                _ => "Не удалось проверить: " + r.Error,
            };
        }
        finally { IsCheckingUpdates = false; }
    }

    [RelayCommand]
    private void OpenReleasePage()
    {
        var url = AvailableUpdate?.PageUrl ?? UpdateService.ReleasesUrl;
        if (!string.IsNullOrWhiteSpace(url)) Shell.OpenUrl(url);
    }

    /// <summary>Скачивает подходящий файл релиза (установщик или portable-архив), затем перезапускает Fluo уже обновлённым.</summary>
    [RelayCommand]
    private async Task DownloadUpdateAsync()
    {
        var u = AvailableUpdate;
        if (u == null || IsDownloadingUpdate) return;
        if (u.PickAsset(AppPaths.IsPortable) == null) { Shell.OpenUrl(u.PageUrl); return; }
        IsDownloadingUpdate = true;
        try
        {
            var progress = new Progress<double>(f => DownloadUpdateText = $"Скачивание… {f * 100:0}%");
            DownloadUpdateText = "Скачивание…";
            if (!await UpdateInstaller.PrepareAsync(u, progress)) { Shell.OpenUrl(u.PageUrl); return; }
            DownloadUpdateText = "Установить и перезапустить";
            if (AppServices.Sessions.Active.Count > 0)
            {
                AppServices.Toasts.Show("Обновление скачано", "Сейчас запущена игра. Установите обновление после окончания сессии или просто закройте Fluo.",
                    ToastKind.Info, seconds: 8);
                UpdateInstaller.InstallOnExitRequested = true;
                return;
            }
            var c = Fluo.App.Dialogs.Dialogs.Choose("Установить обновление",
                $"Fluo {u.Version.ToString(3)} скачан. Программа закроется, обновится и запустится снова. Библиотека, настройки и история сохраняются.",
                "Установить сейчас", "Позже (при закрытии Fluo)");
            if (c == 0) UpdateInstaller.InstallNow();
            else if (c == 1) UpdateInstaller.InstallOnExitRequested = true;
        }
        catch (Exception ex)
        {
            DownloadUpdateText = "Скачать и установить";
            AppServices.Toasts.Show("Не удалось скачать обновление", ex.Message, ToastKind.Error, "Страница релиза", () => Shell.OpenUrl(u.PageUrl), 10);
        }
        finally { IsDownloadingUpdate = false; }
    }

    [RelayCommand]
    private void SkipUpdate()
    {
        if (AvailableUpdate == null) return;
        var v = AvailableUpdate.Version.ToString(3);
        AppServices.Settings.Update(s => s.SkippedUpdateVersion = v);
        AppServices.Toasts.Show("Версия пропущена", $"Fluo не будет напоминать о версии {v} при запуске.", ToastKind.Info, seconds: 3);
    }
}
