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

    /// <summary>Скачивание выполняет браузер пользователя: прямая ссылка на файл установщика/архива из релиза.</summary>
    [RelayCommand]
    private void DownloadUpdate()
    {
        var u = AvailableUpdate;
        if (u == null) return;
        var asset = u.PickAsset(AppPaths.IsPortable);
        Shell.OpenUrl(asset?.Url ?? u.PageUrl);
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
