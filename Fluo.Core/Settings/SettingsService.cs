using System.Text.Json;
using System.Text.Json.Serialization;

namespace Fluo.Core.Settings;

/// <summary>Хранение настроек в settings.json с атомарной записью (tmp + replace), чтобы не потерять их при сбое.</summary>
public sealed class SettingsService
{
    public static readonly JsonSerializerOptions Json = new()
    {
        WriteIndented = true,
        Converters = { new JsonStringEnumConverter() },
        DefaultIgnoreCondition = JsonIgnoreCondition.Never,
    };

    private readonly object _sync = new();
    public AppSettings Current { get; private set; } = new();
    public event Action? Changed;

    public void Load()
    {
        try
        {
            if (File.Exists(AppPaths.SettingsFile))
            {
                var s = JsonSerializer.Deserialize<AppSettings>(File.ReadAllText(AppPaths.SettingsFile), Json);
                if (s != null) Current = s;
            }
            else if (File.Exists(AppPaths.SettingsFile + ".bak"))
            {
                var s = JsonSerializer.Deserialize<AppSettings>(File.ReadAllText(AppPaths.SettingsFile + ".bak"), Json);
                if (s != null) Current = s;
            }
        }
        catch (Exception ex)
        {
            Log.Error("Не удалось прочитать settings.json, используются значения по умолчанию", ex);
            try { File.Copy(AppPaths.SettingsFile, AppPaths.SettingsFile + ".broken", true); } catch { }
            Current = new AppSettings();
        }
        Migrate();
    }

    /// <summary>Одноразовые изменения значений по умолчанию для уже существующих настроек.</summary>
    private void Migrate()
    {
        var s = Current;
        if (s.SchemaVersion >= AppSettings.CurrentSchema) return;
        if (s.SchemaVersion < 2)
        {
            // v2: время считается только при активном окне игры и без простоя
            s.CountOnlyWhenForeground = true;
            if (s.IdleTimeoutMinutes <= 0) s.IdleTimeoutMinutes = 3;
        }
        s.SchemaVersion = AppSettings.CurrentSchema;
        try { Save(); } catch { }
    }

    public void Save()
    {
        lock (_sync)
        {
            try
            {
                var tmp = AppPaths.SettingsFile + ".tmp";
                File.WriteAllText(tmp, JsonSerializer.Serialize(Current, Json));
                if (File.Exists(AppPaths.SettingsFile))
                    File.Replace(tmp, AppPaths.SettingsFile, AppPaths.SettingsFile + ".bak", true);
                else
                    File.Move(tmp, AppPaths.SettingsFile);
            }
            catch (Exception ex) { Log.Error("Ошибка сохранения настроек", ex); }
        }
        Changed?.Invoke();
    }

    public void Update(Action<AppSettings> change)
    {
        change(Current);
        Save();
    }
}
