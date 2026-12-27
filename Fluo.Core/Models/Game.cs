namespace Fluo.Core.Models;

/// <summary>Статус прохождения.</summary>
public enum GameStatus
{
    NotStarted = 0, // Не начата
    Playing = 1,    // Прохожу
    Paused = 2,     // Приостановлена
    Completed = 3,  // Пройдена
    Postponed = 4,  // Отложена
    Dropped = 5,    // Брошена
}

public enum IdentifyState
{
    None = 0,      // ещё не определялась
    Linked = 1,    // привязана к VNDB
    Pending = 2,   // есть кандидаты, нужно подтверждение пользователя
    NotFound = 3,  // ничего не найдено
    Manual = 4,    // пользователь отказался от привязки
}

public sealed class Game
{
    public long Id { get; set; }
    public string Title { get; set; } = "";
    public string FolderPath { get; set; } = "";
    /// <summary>Путь к exe: относительный от FolderPath или абсолютный (если вне папки).</summary>
    public string? ExePath { get; set; }
    public string? WorkingDir { get; set; }
    public string? LaunchArgs { get; set; }
    public bool RunAsAdmin { get; set; }
    /// <summary>Запуск через программу-обёртку (например, Locale Emulator: LEProc.exe). Аргументы: {exe} заменяется путём к игре.</summary>
    public string? WrapperPath { get; set; }
    public string? WrapperArgs { get; set; }
    /// <summary>Запуск с эмулируемой локалью через Locale Emulator / Locale Remulator / Ntleas (Off — системная локаль).</summary>
    public Fluo.Core.Launch.LocaleMethod LocaleMethod { get; set; }
    /// <summary>Эмулируемая локаль: "ja-JP" или "ru-RU" (null — японская).</summary>
    public string? Locale { get; set; }
    /// <summary>Доп. имена процессов игры через запятую (если игра запускается внешним лаунчером из другой папки).</summary>
    public string? ExtraProcessNames { get; set; }
    public string? Engine { get; set; }
    public string? Fingerprint { get; set; }
    public long ExeSize { get; set; }

    public string? VndbId { get; set; }
    /// <summary>AppID Steam, если игра установлена через Steam (steamapps\common).</summary>
    public int? SteamAppId { get; set; }
    /// <summary>Запускать через клиент Steam (для активности на аккаунте). Только для игр со SteamAppId.</summary>
    public bool LaunchViaSteam { get; set; } = true;
    public IdentifyState IdentifyState { get; set; }
    /// <summary>Выбранный пользователем релиз VNDB (перевод, в том числе машинный).</summary>
    public ReleaseInfo? Release { get; set; }
    /// <summary>Переводчик, указанный вручную (перекрывает издателя выбранного релиза).</summary>
    public string? TranslatorManual { get; set; }

    /// <summary>Переводчик(и): вручную или издатели выбранного релиза.</summary>
    public IReadOnlyList<string> Translators =>
        !string.IsNullOrWhiteSpace(TranslatorManual)
            ? TranslatorManual!.Split(new[] { ',', ';' }, StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries)
            : Release?.Publishers ?? (IReadOnlyList<string>)Array.Empty<string>();
    public DateTime? MetaUpdatedUtc { get; set; }

    public GameStatus Status { get; set; }
    public bool Favorite { get; set; }
    public bool Hidden { get; set; }
    /// <summary>Пользовательская оценка 1.0–10.0 с шагом 0.1.</summary>
    public double? UserRating { get; set; }
    public string? UserReview { get; set; }
    public string? Notes { get; set; }
    /// <summary>Notes личного списка VNDB (отдельно от локального отзыва).</summary>
    public string? VndbNotes { get; set; }

    /// <summary>Нормализация оценки: 1.0–10.0, одна десятая; иначе null.</summary>
    public static double? NormalizeRating(double? v)
    {
        if (v is not double d || double.IsNaN(d)) return null;
        d = Math.Round(d, 1, MidpointRounding.AwayFromZero);
        return d is >= 1.0 and <= 10.0 ? d : null;
    }

    public DateTime DateAddedUtc { get; set; }
    public DateTime? LastPlayedUtc { get; set; }
    public long TotalSeconds { get; set; }
    public long LastSessionSeconds { get; set; }
    public long TotalCharsRead { get; set; }
    public long LastSessionChars { get; set; }

    public bool IsMissing { get; set; }
    /// <summary>Пути в хранилище лаунчера (формат AppPaths.ToStoragePath).</summary>
    public string? CoverPath { get; set; }
    public string? BannerPath { get; set; }
    public bool CustomCover { get; set; }
    public bool CustomBanner { get; set; }
    public long? UpscaleProfileId { get; set; }
    /// <summary>Пользовательские жанры (дополняют жанры из VNDB).</summary>
    public List<string> CustomGenres { get; set; } = new();

    /// <summary>Метаданные VNDB (кэш), загружаются вместе с библиотекой.</summary>
    public VnMetadata? Meta { get; set; }

    public string? ResolveExe()
    {
        if (string.IsNullOrWhiteSpace(ExePath)) return null;
        return Path.IsPathRooted(ExePath) ? ExePath : Path.Combine(FolderPath, ExePath);
    }

    public string ResolveWorkingDir()
    {
        if (!string.IsNullOrWhiteSpace(WorkingDir))
            return Path.IsPathRooted(WorkingDir) ? WorkingDir! : Path.Combine(FolderPath, WorkingDir!);
        var exe = ResolveExe();
        return exe != null ? Path.GetDirectoryName(exe) ?? FolderPath : FolderPath;
    }

    public bool IsSteam => SteamAppId != null;

    public string VndbUrl => VndbId == null ? "" : $"https://vndb.org/{VndbId}";

    public string DisplayTitle => string.IsNullOrWhiteSpace(Title) ? Path.GetFileName(FolderPath) : Title;

    public int? Year => Meta?.Year;

    public IEnumerable<string> Genres
    {
        get
        {
            var set = new List<string>();
            if (Meta != null) set.AddRange(Meta.Genres);
            foreach (var g in CustomGenres) if (!set.Contains(g, StringComparer.OrdinalIgnoreCase)) set.Add(g);
            return set;
        }
    }
}

/// <summary>Релиз VNDB (издание): язык, тип (Relation), издатель/переводчик.</summary>
public sealed class ReleaseInfo
{
    public string Id { get; set; } = "";
    public string Title { get; set; } = "";
    /// <summary>Relation в VNDB: complete / partial / trial.</summary>
    public string? Rtype { get; set; }
    public List<string> Languages { get; set; } = new();
    /// <summary>Машинный перевод.</summary>
    public bool Mtl { get; set; }
    public bool Official { get; set; } = true;
    public bool Patch { get; set; }
    public bool Freeware { get; set; }
    public string? Released { get; set; }
    public List<string> Platforms { get; set; } = new();
    public List<string> Publishers { get; set; } = new();
    public List<string> Developers { get; set; } = new();
    public int? MinAge { get; set; }
    public string Url => "https://vndb.org/" + Id;
}
