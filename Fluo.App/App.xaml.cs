using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows;
using System.Windows.Threading;
using Fluo.App.Services;
using Fluo.Core;
using Fluo.Core.Data;
using Fluo.Core.Settings;
using Fluo.Core.Upscale;

namespace Fluo.App;

public partial class App : Application
{
    private Mutex? _single;
    private EventWaitHandle? _activateEvent;
    private DispatcherTimer? _maintenance;

    protected override void OnStartup(StartupEventArgs e)
    {
        // Один экземпляр: повторный запуск активирует уже открытое окно
        // При перезапуске (--restart, например после восстановления из резервной копии) ждём, пока старый процесс освободит мьютекс
        _single = new Mutex(false, "Fluo.VNLauncher.SingleInstance");
        bool first;
        try { first = _single.WaitOne(e.Args.Contains("--restart") ? 20000 : 0); }
        catch (AbandonedMutexException) { first = true; }
        _activateEvent = new EventWaitHandle(false, EventResetMode.AutoReset, "Fluo.VNLauncher.Activate");
        if (!first)
        {
            // Передаём команду (например, --play <id> из ярлыка) работающему экземпляру
            var cmd = ParsePlayArg(e.Args);
            if (cmd != null) try { File.WriteAllText(CommandFile, cmd.Value.ToString()); } catch { }
            _activateEvent.Set();
            Shutdown();
            return;
        }

        base.OnStartup(e);
        DispatcherUnhandledException += OnUiException;
        AppDomain.CurrentDomain.UnhandledException += (_, a) => Log.Error("Необработанное исключение", a.ExceptionObject as Exception);
        TaskScheduler.UnobservedTaskException += (_, a) => { Log.Error("Unobserved task", a.Exception); a.SetObserved(); };

        try
        {
            AppPaths.Initialize();
            Log.Init();
            Log.Info($"Fluo {typeof(App).Assembly.GetName().Version} запущен. Данные: {AppPaths.DataRoot}");
        }
        catch (Exception ex)
        {
            MessageBox.Show("Не удалось создать папку данных приложения:\n" + ex.Message, "Fluo", MessageBoxButton.OK, MessageBoxImage.Error);
            Shutdown(1);
            return;
        }

        UpscalerClient.RestoreMouseSpeedIfNeeded();

        var settings = new SettingsService();
        settings.Load();
        LocalizationService.SetLanguage(settings.Current.Language);
        ThemeManager.ApplySettings(settings.Current);
        ThemeManager.ApplyFont(settings.Current.AppFont);

        var db = new Database(AppPaths.DatabaseFile);
        try { db.Initialize(); }
        catch (Exception ex)
        {
            Log.Error("Ошибка БД", ex);
            MessageBox.Show("Не удалось открыть базу данных библиотеки:\n" + ex.Message +
                            "\n\nВы можете восстановить библиотеку из резервной копии после устранения проблемы.", "Fluo", MessageBoxButton.OK, MessageBoxImage.Error);
            Shutdown(1);
            return;
        }

        AppServices.Initialize(settings, db);
        AppServices.Library.Load();
        AppServices.Sessions.RecoverUnfinished(AppServices.Library.Games);

        var main = new MainWindow();
        MainWindow = main;
        main.Show();

        VndbUi.Attach();
        AppServices.Runtime.ApplyHotkeys();
        _ = AppServices.Runtime.RefreshAlgorithmsAsync();
        StartBackgroundWork();
        if (ParsePlayArg(e.Args) is long playId) Dispatcher.BeginInvoke(() => PlayById(playId), DispatcherPriority.ApplicationIdle);

        // Ожидание сигнала от второго экземпляра
        var ev = _activateEvent;
        var t = new Thread(() =>
        {
            while (true)
            {
                try { ev.WaitOne(); } catch { return; }
                Dispatcher.BeginInvoke(() =>
                {
                    long? id = null;
                    try
                    {
                        if (File.Exists(CommandFile) && long.TryParse(File.ReadAllText(CommandFile).Trim(), out var v)) id = v;
                        File.Delete(CommandFile);
                    }
                    catch { }
                    if (id != null) PlayById(id.Value); else main.BringToFront();
                });
            }
        }) { IsBackground = true };
        t.Start();
    }

    private static string CommandFile => Path.Combine(Path.GetTempPath(), "fluo_command.txt");

    /// <summary>Аргумент «--play &lt;id&gt;» (ярлык игры на рабочем столе).</summary>
    private static long? ParsePlayArg(string[] args)
    {
        for (int i = 0; i < args.Length - 1; i++)
            if (args[i].Equals("--play", StringComparison.OrdinalIgnoreCase) && long.TryParse(args[i + 1], out var id)) return id;
        return null;
    }

    private static void PlayById(long id)
    {
        var g = AppServices.Library.Find(id);
        if (g == null) { AppServices.Toasts.Show("Игра не найдена", $"В библиотеке нет игры с id {id}.", ToastKind.Warning); return; }
        AppServices.Runtime.Play(g);
    }

    /// <summary>Тихая проверка новой версии на GitHub при запуске (не чаще раза в сутки). С автообновлением — фоновая загрузка.</summary>
    private static async Task CheckUpdatesOnStartupAsync()
    {
        var s = AppServices.Settings.Current;
        if ((!s.CheckUpdatesOnStartup && !s.AutoInstallUpdates) || string.IsNullOrWhiteSpace(Fluo.Core.Updates.UpdateService.GitHubRepo)) return;
        if (!s.AutoInstallUpdates && s.LastUpdateCheckUtc is { } last && DateTime.UtcNow - last < TimeSpan.FromHours(20)) return;
        await Task.Delay(TimeSpan.FromSeconds(20));
        var r = await Fluo.Core.Updates.UpdateService.CheckAsync();
        if (r.Status == Fluo.Core.Updates.UpdateCheckStatus.Error) return;
        AppServices.Settings.Update(x => x.LastUpdateCheckUtc = DateTime.UtcNow);
        if (r.Status != Fluo.Core.Updates.UpdateCheckStatus.UpdateAvailable || r.Update == null) return;
        var v = r.Update.Version.ToString(3);
        if (s.SkippedUpdateVersion == v) return;
        var page = r.Update.PageUrl;
        if (AppServices.Settings.Current.AutoInstallUpdates)
        {
            try
            {
                if (await UpdateInstaller.PrepareAsync(r.Update))
                {
                    AppServices.Toasts.Show("Fluo " + v + " скачан",
                        "Обновление установится при закрытии Fluo.", ToastKind.Success,
                        "Перезапустить сейчас", () => { if (AppServices.Sessions.Active.Count == 0) UpdateInstaller.InstallNow();
                            else AppServices.Toasts.Show("Сейчас запущена игра", "Обновление установится при закрытии Fluo.", ToastKind.Info, seconds: 5); }, 12);
                    return;
                }
            }
            catch (Exception ex) { Log.Warn("Автообновление: " + ex.Message); }
        }
        AppServices.Toasts.Show("Доступно обновление Fluo " + v,
            "Подробности и установка — в Настройки → Данные и о программе.", ToastKind.Info,
            "Открыть релиз", () => Shell.OpenUrl(page), 12);
    }

    private void StartBackgroundWork()
    {
        _ = Dispatcher.BeginInvoke(async () => { try { await CheckUpdatesOnStartupAsync(); } catch (Exception ex) { Log.Error("Проверка обновлений при запуске", ex); } },
            DispatcherPriority.ApplicationIdle);
        var s = AppServices.Settings.Current;
        Dispatcher.BeginInvoke(async () =>
        {
            try
            {
                if (s.ScanOnStartup && s.ScanRoots.Count > 0)
                    await ((MainWindow)MainWindow).ViewModel.ScanAsync(silent: true);
                AppServices.MetaQueue.EnqueueMaintenance();
                var backup = await AppServices.Backup.RunAutoBackupIfDueAsync(CancellationToken.None);
                if (backup != null) AppServices.Toasts.Show("Автоматическая резервная копия создана", backup, ToastKind.Success);
                // Синхронизация с личным списком VNDB при запуске (отправка очереди + проверка изменений на сайте)
                if (AppServices.Sync.IsConnected && s.VndbSyncOnStartup && s.VndbInitialSyncDone)
                    _ = AppServices.Sync.ProcessAsync(full: true, CancellationToken.None);
                else if (AppServices.Sync.IsConnected && !s.VndbInitialSyncDone)
                    AppServices.Toasts.Show("Аккаунт VNDB подключён", "Завершите первичную синхронизацию, чтобы изменения отправлялись автоматически.",
                        ToastKind.Info, "Открыть", () => VndbUi.OpenAccountSettings());
            }
            catch (Exception ex) { Log.Error("Фоновые задачи при запуске", ex); }
        }, DispatcherPriority.ApplicationIdle);

        // Периодические задачи: автосканирование, повтор VNDB после офлайна, автобэкап
        DateTime lastScan = DateTime.UtcNow;
        _maintenance = new DispatcherTimer { Interval = TimeSpan.FromMinutes(1) };
        _maintenance.Tick += async (_, _) =>
        {
            try
            {
                var cur = AppServices.Settings.Current;
                if (cur.AutoScanIntervalMinutes > 0 && (DateTime.UtcNow - lastScan).TotalMinutes >= cur.AutoScanIntervalMinutes)
                {
                    lastScan = DateTime.UtcNow;
                    await ((MainWindow)MainWindow).ViewModel.ScanAsync(silent: true);
                }
                if (AppServices.MetaQueue.IsOffline && DateTime.UtcNow.Minute % 5 == 0) AppServices.MetaQueue.RetryDeferred();
                // VNDB: периодическая проверка изменений на сайте и повтор отправки очереди после восстановления соединения
                var sync = AppServices.Sync;
                if (sync.IsConnected && cur.VndbSyncEnabled && cur.VndbInitialSyncDone && !sync.IsBusy)
                {
                    var due = cur.VndbCheckIntervalMinutes > 0 &&
                              (cur.VndbLastCheckUtc == null || (DateTime.UtcNow - cur.VndbLastCheckUtc.Value).TotalMinutes >= cur.VndbCheckIntervalMinutes);
                    if (due) _ = sync.ProcessAsync(full: true, CancellationToken.None);
                    else if (sync.PendingCount > 0 && (!sync.IsOffline || DateTime.UtcNow.Minute % 2 == 0)) _ = sync.ProcessAsync(full: false, CancellationToken.None);
                }
                if (DateTime.UtcNow.Minute == 0)
                {
                    AppServices.MetaQueue.EnqueueMaintenance();
                    await AppServices.Backup.RunAutoBackupIfDueAsync(CancellationToken.None);
                }
            }
            catch (Exception ex) { Log.Warn("Периодические задачи: " + ex.Message); }
        };
        _maintenance.Start();
    }

    private void OnUiException(object sender, DispatcherUnhandledExceptionEventArgs e)
    {
        Log.Error("Ошибка интерфейса", e.Exception);
        e.Handled = true;
        try { AppServices.Toasts?.Show("Произошла ошибка", e.Exception.Message, ToastKind.Error, seconds: 8); }
        catch { MessageBox.Show(e.Exception.Message, "Fluo", MessageBoxButton.OK, MessageBoxImage.Error); }
    }

    protected override void OnExit(ExitEventArgs e)
    {
        _maintenance?.Stop();
        try { UpdateInstaller.InstallOnExit(); } catch (Exception ex) { Log.Error("Установка обновления при выходе", ex); }
        if (AppServices.Settings != null) AppServices.FlushVndbOnExit(TimeSpan.FromSeconds(6));
        if (AppServices.Settings != null) AppServices.Shutdown();
        Log.Info("Fluo завершён");
        try { _single?.ReleaseMutex(); } catch { }
        base.OnExit(e);
    }
}
