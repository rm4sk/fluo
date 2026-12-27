namespace Fluo.Core.Models;

public enum SessionState { Running = 0, Completed = 1, Recovered = 2 }

public sealed class PlaySession
{
    public long Id { get; set; }
    public long GameId { get; set; }
    public DateTime StartUtc { get; set; }
    public DateTime? EndUtc { get; set; }
    public long DurationSeconds { get; set; }
    public long CharsRead { get; set; }
    public long LinesRead { get; set; }
    public DateTime LastHeartbeatUtc { get; set; }
    public SessionState State { get; set; }
    public string? ExePath { get; set; }
}

public sealed class Screenshot
{
    public long Id { get; set; }
    public long GameId { get; set; }
    /// <summary>Путь хранилища (AppPaths.ToStoragePath) или абсолютный.</summary>
    public string FilePath { get; set; } = "";
    public DateTime CreatedUtc { get; set; }
    public DateTime AddedUtc { get; set; }
    public int Width { get; set; }
    public int Height { get; set; }
    public long FileSize { get; set; }
    /// <summary>hotkey / overlay / manual / import / upscaled</summary>
    public string Source { get; set; } = "manual";
    public string? Note { get; set; }

    public string FullPath => AppPaths.FromStoragePath(FilePath) ?? FilePath;
}

public sealed class Collection
{
    public long Id { get; set; }
    public string Name { get; set; } = "";
    public int SortOrder { get; set; }
    public HashSet<long> GameIds { get; set; } = new();
}
