using System.Text.Json.Serialization;

namespace Fluo.Core.Models;

/// <summary>Кэшированные метаданные визуальной новеллы из VNDB (хранятся в SQLite как JSON).</summary>
public sealed class VnMetadata
{
    public string VndbId { get; set; } = "";
    public string Title { get; set; } = "";
    public string? AltTitle { get; set; }
    public List<VnTitle> Titles { get; set; } = new();
    public List<string> Aliases { get; set; } = new();
    public string? Description { get; set; }
    public string? Released { get; set; }
    public double? Rating { get; set; }        // 10..100
    public int VoteCount { get; set; }
    public int? LengthMinutes { get; set; }
    public int? LengthCategory { get; set; }   // 1..5 (VNDB length)
    public List<string> Languages { get; set; } = new();
    public List<string> OriginalLanguages { get; set; } = new();
    public List<string> Platforms { get; set; } = new();
    public int? AgeRating { get; set; }
    public List<string> Developers { get; set; } = new();
    public List<string> Publishers { get; set; } = new();
    public string? ImageUrl { get; set; }
    public double ImageSexual { get; set; }
    public List<VnScreenshot> Screenshots { get; set; } = new();
    public List<VnTag> Tags { get; set; } = new();
    public List<string> Genres { get; set; } = new();
    /// <summary>Кэш персонажей VN из VNDB (null — ещё не загружались).</summary>
    public List<VnCharacter>? Characters { get; set; }
    /// <summary>Версия формата кэша персонажей (2 — включает сэйю va).</summary>
    public int CharactersVersion { get; set; }
    public DateTime FetchedUtc { get; set; }

    [JsonIgnore]
    public int? Year => Released != null && Released.Length >= 4 && int.TryParse(Released[..4], out var y) ? y : null;

    [JsonIgnore]
    public double? Rating10 => Rating.HasValue ? Math.Round(Rating.Value / 10.0, 2) : null;

    /// <summary>Все известные названия (для поиска по библиотеке и сопоставления).</summary>
    public IEnumerable<string> AllNames()
    {
        yield return Title;
        if (!string.IsNullOrEmpty(AltTitle)) yield return AltTitle!;
        foreach (var t in Titles)
        {
            if (!string.IsNullOrEmpty(t.Title)) yield return t.Title;
            if (!string.IsNullOrEmpty(t.Latin)) yield return t.Latin!;
        }
        foreach (var a in Aliases) yield return a;
    }
}

public sealed class VnTitle
{
    public string Title { get; set; } = "";
    public string? Latin { get; set; }
    public string? Lang { get; set; }
    public bool Main { get; set; }
}

public sealed class VnScreenshot
{
    public string Url { get; set; } = "";
    public string? Thumbnail { get; set; }
    public double Sexual { get; set; }
    public double Violence { get; set; }
}

public sealed class VnTag
{
    public string Id { get; set; } = "";
    public string Name { get; set; } = "";
    /// <summary>cont — содержание, ero — сексуальное содержание, tech — технические.</summary>
    public string Category { get; set; } = "cont";
    public double Rating { get; set; }
    public int Spoiler { get; set; }
}

public sealed class VnCharacter
{
    public string Id { get; set; } = "";
    public string Name { get; set; } = "";
    public string? Original { get; set; }
    public List<string> Aliases { get; set; } = new();
    /// <summary>Исходное описание VNDB (сохраняет блоки [spoiler] для переключения видимости спойлеров).</summary>
    public string? Description { get; set; }
    /// <summary>main / primary / side / appears</summary>
    public string Role { get; set; } = "appears";
    public int Spoiler { get; set; }
    public string? ImageUrl { get; set; }
    public double ImageSexual { get; set; }
    public double ImageViolence { get; set; }
    /// <summary>m / f / b / a (без спойлеров)</summary>
    public string? Sex { get; set; }
    public string? SexSpoiler { get; set; }
    public int? Age { get; set; }
    /// <summary>[месяц, день]</summary>
    public int[]? Birthday { get; set; }
    public string? BloodType { get; set; }
    public int? Height { get; set; }
    public int? Weight { get; set; }
    public int? Bust { get; set; }
    public int? Waist { get; set; }
    public int? Hips { get; set; }
    public string? Cup { get; set; }
    public List<VnCharacterTrait> Traits { get; set; } = new();
    public List<VnVoiceActor> VoiceActors { get; set; } = new();
}

public sealed class VnVoiceActor
{
    public string StaffId { get; set; } = "";
    public string Name { get; set; } = "";
    public string? Original { get; set; }
    public string? Note { get; set; }
}

public sealed class VnCharacterTrait
{
    public string Id { get; set; } = "";
    public string Name { get; set; } = "";
    public string? Group { get; set; }
    public int Spoiler { get; set; }
}

/// <summary>Кандидат при поиске/автоопределении.</summary>
public sealed class VnCandidate
{
    public string Id { get; set; } = "";
    public string Title { get; set; } = "";
    public string? AltTitle { get; set; }
    public string? Released { get; set; }
    public string? ImageUrl { get; set; }
    public double ImageSexual { get; set; }
    public double? Rating { get; set; }
    public List<string> Developers { get; set; } = new();
    /// <summary>Основные названия (title, alttitle, titles[]).</summary>
    public List<string> AllNames { get; set; } = new();
    /// <summary>Альтернативные названия (aliases) — при сопоставлении имеют меньший вес.</summary>
    public List<string> Aliases { get; set; } = new();
    public int VoteCount { get; set; }
    /// <summary>0..1 — оценка совпадения с названием папки.</summary>
    public double Score { get; set; }
    public string ScoreText => $"{Score * 100:0}%";
    public string? Year => Released is { Length: >= 4 } ? Released[..4] : null;
}
