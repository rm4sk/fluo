using Fluo.Core.Backup;
using Fluo.Core.Data;
using Fluo.Core.Discord;
using Fluo.Core.Launch;
using Fluo.Core.Library;
using Fluo.Core.Media;
using Fluo.Core.Reading;
using Fluo.Core.Settings;
using Fluo.Core.Upscale;
using Fluo.Core.Vndb;

namespace Fluo.App.Services;

/// <summary>Корневой контейнер сервисов приложения (композиция модулей).</summary>
public static class AppServices
{
    public static SettingsService Settings { get; private set; } = null!;
    public static Database Db { get; private set; } = null!;
    public static LibraryService Library { get; private set; } = null!;
    public static VndbClient Vndb { get; private set; } = null!;
    public static ImageStore Images { get; private set; } = null!;
    public static MetadataService Metadata { get; private set; } = null!;
    public static MetadataQueue MetaQueue { get; private set; } = null!;
    public static SessionManager Sessions { get; private set; } = null!;
    public static BackupService Backup { get; private set; } = null!;
    public static UpscalerClient Upscaler { get; private set; } = null!;
    public static HotkeyService Hotkeys { get; private set; } = null!;
    public static ScreenshotService Screenshots { get; private set; } = null!;
    public static GameRuntime Runtime { get; private set; } = null!;
    public static ToastService Toasts { get; private set; } = null!;
    public static ProfileService Profiles { get; private set; } = null!;
    public static VndbSyncService Sync { get; private set; } = null!;
    public static Fluo.Core.Translation.TranslationService Translator { get; private set; } = null!;
    public static ReadingTrackerService Reading { get; private set; } = null!;
    public static DiscordPresenceService Discord { get; private set; } = null!;

    public static void Initialize(SettingsService settings, Database db)
    {
        Settings = settings;
        Db = db;
        Toasts = new ToastService();
        Library = new LibraryService(db, settings);
        Vndb = new VndbClient();
        Library.SteamVnResolver = (ids, ct) => Vndb.FindVnBySteamAsync(ids, ct);
        Images = new ImageStore(Vndb.Http);
        Metadata = new MetadataService(Vndb, db, settings, Images);
        MetaQueue = new MetadataQueue(Metadata, Library, settings);
        Sessions = new SessionManager(db, settings);
        Reading = new ReadingTrackerService(settings);
        Sessions.AttachReadingTracker(Reading);
        Reading.Start();
        Discord = new DiscordPresenceService(Sessions, settings);
        Discord.Start();
        Backup = new BackupService(db, settings);
        Upscaler = new UpscalerClient();
        Profiles = new ProfileService(db, settings);
        Hotkeys = new HotkeyService();
        Screenshots = new ScreenshotService(db);
        Runtime = new GameRuntime();
        Translator = new Fluo.Core.Translation.TranslationService(db, settings);
        Sync = new VndbSyncService(Vndb, db, Library, settings);
        Sync.Initialize();
    }

    /// <summary>Отправить накопленные изменения VNDB при закрытии (не дольше timeout).</summary>
    public static void FlushVndbOnExit(TimeSpan timeout)
    {
        try
        {
            var s = Settings.Current;
            if (Sync == null || !Sync.IsConnected || !s.VndbSyncEnabled || !s.VndbSyncOnExit || Sync.PendingCount == 0) return;
            using var cts = new CancellationTokenSource(timeout);
            Task.Run(() => Sync.ProcessAsync(false, cts.Token)).Wait(timeout + TimeSpan.FromSeconds(1));
        }
        catch (Exception ex) { Fluo.Core.Log.Warn("Синхронизация VNDB при закрытии: " + ex.Message); }
    }

    public static void Shutdown()
    {
        try { Runtime?.Shutdown(); } catch { }
        try { Discord?.Dispose(); } catch { }
        try { Reading?.Dispose(); } catch { }
        try { Sessions?.SaveAllOnExit(); } catch { }
        try { Upscaler?.Dispose(); } catch { }
        try { Hotkeys?.Dispose(); } catch { }
        try { MetaQueue?.Dispose(); } catch { }
        try { Translator?.Dispose(); } catch { }
        try { Vndb?.Dispose(); } catch { }
    }
}
