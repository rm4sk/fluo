namespace Fluo.Core.Models;

public enum OverlayPosition { TopCenter, TopLeft, TopRight, BottomCenter, Custom }

/// <summary>Параметры масштабирования и оверлея (сохраняются в профиле).</summary>
public sealed class UpscaleSettings
{
    public string Algorithm { get; set; } = "fsr";
    public double Sharpness { get; set; } = 0.3;
    /// <summary>fit / integer / stretch / fill</summary>
    public string ScaleMode { get; set; } = "fit";
    /// <summary>0 = весь монитор, иначе — размер области вывода.</summary>
    public int TargetWidth { get; set; }
    public int TargetHeight { get; set; }
    /// <summary>auto / wgc / gdi</summary>
    public string CaptureMethod { get; set; } = "auto";
    public bool DrawCursor { get; set; } = true;
    public bool CursorCapture { get; set; } = true;
    public bool AdjustCursorSpeed { get; set; } = true;
    public bool VSync { get; set; } = true;
    /// <summary>Автоматически включать масштабирование после обнаружения окна игры.</summary>
    public bool AutoStart { get; set; }

    public OverlayPosition OverlayPosition { get; set; } = OverlayPosition.TopCenter;
    public double OverlayX { get; set; } = -1;
    public double OverlayY { get; set; } = -1;
    public double OverlayOpacity { get; set; } = 0.85;
    public double OverlayScale { get; set; } = 1.0;

    public bool UseCustomHotkeys { get; set; }
    public HotkeySet Hotkeys { get; set; } = new();

    public UpscaleSettings Clone()
    {
        var c = (UpscaleSettings)MemberwiseClone();
        c.Hotkeys = Hotkeys.Clone();
        return c;
    }
}

public sealed class UpscaleProfile
{
    public long Id { get; set; }
    public string Name { get; set; } = "";
    /// <summary>Если задан — индивидуальный профиль конкретной игры.</summary>
    public long? GameId { get; set; }
    public bool IsBuiltin { get; set; }
    public UpscaleSettings Settings { get; set; } = new();

    public override string ToString() => Name;
}

public static class UpscaleAlgorithms
{
    public sealed record Info(string Id, string Name, string Description);

    /// <summary>Каталог алгоритмов. Фактическая доступность проверяется процессом Fluo.Upscaler (--list-algorithms).</summary>
    public static readonly IReadOnlyList<Info> All = new[]
    {
        new Info("fsr", "AMD FSR 1.0", "Универсальное масштабирование с адаптивной резкостью (EASU + RCAS). Хорошо для текста и иллюстраций."),
        new Info("anime4k_s", "Anime4K x2 (S)", "Нейросетевой апскейл для аниме-графики, быстрый вариант."),
        new Info("anime4k_m", "Anime4K x2 (M)", "Нейросетевой апскейл для аниме-графики, баланс качества и скорости."),
        new Info("anime4k_l", "Anime4K x2 (L)", "Нейросетевой апскейл, максимальное качество, требует мощного GPU."),
        new Info("lanczos", "Lanczos3", "Классическое чёткое увеличение с подавлением ореолов."),
        new Info("bicubic", "Bicubic (Catmull-Rom)", "Мягкое качественное увеличение."),
        new Info("bilinear", "Bilinear", "Самый лёгкий алгоритм, размытее остальных."),
        new Info("nearest", "Nearest / Integer", "Пиксельно-точное увеличение (для пиксель-арта, лучше с режимом «целый множитель»)."),
    };

    public static string NameOf(string id) => All.FirstOrDefault(a => a.Id == id)?.Name ?? id;

    public static readonly (string Id, string Name)[] ScaleModes =
    {
        ("fit", "Вписать с сохранением пропорций"),
        ("integer", "Целый множитель (без искажений)"),
        ("fill", "Заполнить экран (обрезка краёв)"),
        ("stretch", "Растянуть (без сохранения пропорций)"),
    };

    public static readonly (string Id, string Name)[] CaptureMethods =
    {
        ("auto", "Автоматически (WGC, при ошибке GDI)"),
        ("wgc", "Windows Graphics Capture"),
        ("gdi", "GDI (PrintWindow) — совместимость"),
    };
}
