using Fluo.Core.Data;
using Fluo.Core.Models;
using Fluo.Core.Settings;

namespace Fluo.App.Services;

/// <summary>Профили масштабирования: общие (встроенные и пользовательские) и индивидуальные профили игр.</summary>
public sealed class ProfileService
{
    private readonly Database _db;
    private readonly SettingsService _settings;
    public event Action? Changed;

    public ProfileService(Database db, SettingsService settings) { _db = db; _settings = settings; }

    public List<UpscaleProfile> All() => _db.GetProfiles();

    /// <summary>Общие профили (без индивидуальных профилей игр).</summary>
    public List<UpscaleProfile> Shared() => All().Where(p => p.GameId == null).ToList();

    public UpscaleProfile Default()
    {
        var all = All();
        var id = _settings.Current.DefaultProfileId;
        // Без явного выбора — первый встроенный профиль (FSR)
        return all.FirstOrDefault(p => p.Id == id && p.GameId == null) ?? all.Where(p => p.IsBuiltin).OrderBy(p => p.Id).First();
    }

    /// <summary>Действующий профиль игры: назначенный (индивидуальный или общий) либо профиль по умолчанию.</summary>
    public UpscaleProfile ForGame(Game g)
    {
        var all = All();
        if (g.UpscaleProfileId is long id && all.FirstOrDefault(p => p.Id == id) is { } p) return p;
        var own = all.FirstOrDefault(x => x.GameId == g.Id);
        return own ?? Default();
    }

    public UpscaleProfile? IndividualFor(Game g) => All().FirstOrDefault(p => p.GameId == g.Id);

    /// <summary>Создаёт (или обновляет) индивидуальный профиль игры и назначает его.</summary>
    public UpscaleProfile SaveIndividual(Game g, UpscaleSettings s)
    {
        var p = IndividualFor(g) ?? new UpscaleProfile { Name = "Профиль: " + g.DisplayTitle, GameId = g.Id };
        p.Settings = s.Clone();
        _db.SaveProfile(p);
        if (g.UpscaleProfileId != p.Id)
        {
            g.UpscaleProfileId = p.Id;
            AppServices.Library.Save(g);
        }
        Changed?.Invoke();
        return p;
    }

    public void Save(UpscaleProfile p)
    {
        _db.SaveProfile(p);
        Changed?.Invoke();
    }

    public UpscaleProfile CreateShared(string name, UpscaleSettings from)
    {
        var p = new UpscaleProfile { Name = name, Settings = from.Clone() };
        _db.SaveProfile(p);
        Changed?.Invoke();
        return p;
    }

    public void Delete(UpscaleProfile p)
    {
        if (p.IsBuiltin) return;
        _db.DeleteProfile(p.Id);
        foreach (var g in AppServices.Library.Games.Where(g => g.UpscaleProfileId == p.Id))
        {
            g.UpscaleProfileId = null;
            AppServices.Library.Save(g);
        }
        if (_settings.Current.DefaultProfileId == p.Id) _settings.Update(s => s.DefaultProfileId = null);
        Changed?.Invoke();
    }

    public void Assign(Game g, UpscaleProfile? p)
    {
        g.UpscaleProfileId = p?.Id;
        AppServices.Library.Save(g);
        Changed?.Invoke();
    }
}
