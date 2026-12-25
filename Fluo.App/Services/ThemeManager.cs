using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Interop;
using System.Windows.Media;
using Fluo.Core.Settings;

namespace Fluo.App.Services;

public enum Motif { Aurora, Tide }

// Начальный цвет хранится в Sidebar, остальные два оттенка задают переход через всё окно.
public sealed record ThemeGradient(string Middle, string End, Motif Motif);

/// <summary>Палитра готовой темы. Производные цвета (наведение, выделение, градиенты) вычисляются из неё.</summary>
public sealed record ThemeDef(
    string Id, string Name, bool IsDark,
    string Bg, string Sidebar, string Panel, string Panel2, string Card, string Input,
    string Line, string Hover, string Pressed,
    string Text, string SubText, string Muted,
    string Accent, string Accent2,
    string Danger, string Warning, string Star, string ScrollThumb, string Chip, string Placeholder,
    ThemeGradient? Gradient = null);

/// <summary>
/// Темы оформления: 12 готовых палитр.
/// Словарь цветов собирается в коде и подменяет тему в ресурсах приложения; элементы используют DynamicResource
/// и перекрашиваются сразу, без перезапуска.
/// </summary>
public static class ThemeManager
{
    public static readonly IReadOnlyList<ThemeDef> Themes = new[]
    {
        new ThemeDef("Midnight", "Полночь", true,
            "#101622", "#151D2C", "#1B2435", "#222F43", "#202C40", "#141D2C", "#32415A", "#2A3851", "#334562",
            "#EDF3FF", "#BAC9E3", "#9AADC9", "#8EB7FF", "#63E1D2",
            "#FF879E", "#FFCA82", "#FFD284", "#506688", "#28374E", "#202B40"),
        new ThemeDef("Dark", "Графит", true,
            "#16171B", "#1C1D22", "#23252A", "#2C2E36", "#292C32", "#191B20", "#393C45", "#34363E", "#3B3E48",
            "#F3F3F4", "#C8CAD0", "#A7ABB6", "#D2D5FF", "#A8E1C5",
            "#FF8F96", "#FFC384", "#FFD88F", "#616570", "#303239", "#282B31"),
        new ThemeDef("Light", "Фарфор", false,
            "#EFF3FA", "#E6ECF5", "#FAFBFE", "#EFF3FA", "#F7FAFF", "#FDFDFF", "#D1DBE9", "#E0E8F5", "#D3DFF0",
            "#1B2940", "#455672", "#556883", "#2855A9", "#0B7066",
            "#B22B4D", "#865305", "#88570F", "#879AB7", "#E5EDF9", "#E0E8F4"),
        new ThemeDef("Breeze", "Бриз", false,
            "#E9F5FE", "#C3E2FD", "#EFF7FE", "#E2EBF3", "#E8F0F7", "#F8FBFD", "#CCD4DE", "#D5E3F1", "#C7D8EA",
            "#142038", "#3E495E", "#566072", "#164C94", "#005E62",
            "#A62042", "#7F490D", "#815007", "#8F98A7", "#DCE8F5", "#E3EEF8",
            new ThemeGradient("#B9F3EC", "#E3F7F9", Motif.Tide)),
        new ThemeDef("Amoled", "OLED", true,
            "#030406", "#08090B", "#101114", "#191B1E", "#15171A", "#0A0B0E", "#2C2F35", "#202329", "#2D3138",
            "#F2F4F7", "#C5C9CE", "#9A9FA9", "#E2EBF6", "#FFD080",
            "#FF8D91", "#FFD284", "#FFDC97", "#505459", "#1E2126", "#141619"),
        new ThemeDef("Iris", "Ирис", true,
            "#191627", "#201C30", "#282339", "#312B47", "#2D2842", "#1F1A2E", "#463B60", "#3B3253", "#493E64",
            "#F5EFFF", "#CDC3E8", "#B0A3CE", "#BFA4FF", "#F3ADCD",
            "#FF929C", "#FFD493", "#FFD697", "#706089", "#362E4E", "#302945"),
        new ThemeDef("Sepia", "Лён", false,
            "#F4EFE6", "#EFE7D9", "#FDF9F1", "#F6F0E4", "#FBF6EC", "#FFFDF7", "#DDD1BD", "#EFE3D0", "#E8D9C0",
            "#35291F", "#62503F", "#71604B", "#984920", "#326859",
            "#A8313F", "#87520B", "#8A5706", "#A09279", "#F2E9D9", "#ECE0CB"),
        new ThemeDef("Forest", "Хвоя", true,
            "#0E1B19", "#13231F", "#1A2C27", "#223831", "#20332D", "#11231F", "#314D44", "#28443A", "#34564A",
            "#EDF9F2", "#BDD9CA", "#98BAAC", "#86DFB2", "#E7D48F",
            "#FF969B", "#FFD699", "#FFD991", "#537A6D", "#253F36", "#1E352B"),
        new ThemeDef("Lagoon", "Лагуна", true,
            "#0C1B24", "#10232D", "#162D39", "#1D3744", "#1B3440", "#10222C", "#2B4A59", "#214451", "#305565",
            "#E3F7FA", "#B3D6E0", "#96B9C9", "#65DBDE", "#9DC2FF",
            "#FF99A8", "#FFCD8C", "#FFD58A", "#477785", "#1F3E4D", "#1B3642"),
        new ThemeDef("Lilac", "Сирень", false,
            "#F8F0FE", "#E2C8FF", "#F8F3FE", "#ECE6F2", "#F1ECF7", "#FDF9FD", "#D6D0DE", "#E6DCF0", "#DDCFE9",
            "#271936", "#4F425C", "#5E5469", "#63308B", "#902653",
            "#A62042", "#7F490D", "#7F4F07", "#9C93A6", "#EBE2F4", "#F0E8F8",
            new ThemeGradient("#FFCFE9", "#F5E6FF", Motif.Aurora)),
        new ThemeDef("Sage", "Шалфей", false,
            "#EAF2ED", "#E1EBE5", "#F7FBF6", "#EAF2EA", "#F2F8F3", "#FCFEFC", "#C9D9CE", "#DDEBE2", "#CFDFD4",
            "#18362E", "#3F594E", "#506B5E", "#1B6756", "#5C6929",
            "#AC3349", "#865100", "#855308", "#829F91", "#E3EFE7", "#DFEAE1"),
        new ThemeDef("Peony", "Пион", false,
            "#F7EFF3", "#F2E6EC", "#FFFAFB", "#F8EEF3", "#FDF7FA", "#FFFDFD", "#E4D2DC", "#F3DFE8", "#ECD1E0",
            "#3D2332", "#66465B", "#795B6C", "#A13862", "#6550A0",
            "#B02740", "#865210", "#885400", "#AD8599", "#F5E5EC", "#EEDDE6"),
    };

    public static string Current { get; private set; } = "Dark";
    public static string CurrentFont { get; private set; } = "System";
    public static ThemeDef CurrentDef { get; private set; } = Find(Current);
    public static bool IsDark => CurrentDef.IsDark;
    public static event Action? ThemeChanged;

    private static ResourceDictionary? _applied;
    private static ResourceDictionary? _appliedFont;

    public static ThemeDef Find(string? id)
    {
        // Совместимость с настройками 1.6.4. Сохраняем светлый или тёмный режим.
        var key = id switch
        {
            "DiscordLight" => "Light",
            "DiscordOnyx" => "Amoled",
            "Sakura" => "Iris",
            "DiscordAsh" or "DiscordDark" or "Sunset" => "Dark",
            _ => id
        };
        return Themes.FirstOrDefault(t => t.Id == key) ?? Themes.First(t => t.Id == "Dark");
    }

    // Карточка темы и само окно должны показывать одни и те же сохранённые цвета.
    internal static ThemeDef WithSavedAccents(ThemeDef theme, AppSettings settings)
    {
        if (settings.ThemeAccentOwner != theme.Id) return theme;
        return theme with
        {
            Accent = AccentOrDefault(settings.ThemeAccent, theme.Accent),
            Accent2 = AccentOrDefault(settings.ThemeAccent2, theme.Accent2)
        };
    }

    /// <summary>Применяет шрифт и оптимизированную под него типографику (System / GoogleSans).</summary>
    public static void ApplyFont(string? fontId)
    {
        bool google = string.Equals(fontId, "GoogleSans", StringComparison.OrdinalIgnoreCase);
        var d = new ResourceDictionary();
        if (google)
        {
            var gs = new FontFamily(new Uri("pack://application:,,,/Fluo;component/Assets/Fonts/"), "./#Google Sans");
            d["UiFont"] = gs;
            d["DisplayFont"] = gs;
            d["BaseFontSize"] = 13.5;
            d["H1FontSize"] = 26.0;
            d["H2FontSize"] = 20.0;
            d["H3FontSize"] = 15.0;
            d["TopNavFontSize"] = 13.5;
            d["H1Weight"] = FontWeights.SemiBold;
            d["H2Weight"] = FontWeights.Medium;
            d["H3Weight"] = FontWeights.Medium;
            d["UiEmphasisWeight"] = FontWeights.Medium;
            d["SettingTitleWeight"] = FontWeights.Medium;
            d["ButtonWeight"] = FontWeights.Medium;
            d["AccentButtonWeight"] = FontWeights.Medium;
            d["PlayButtonWeight"] = FontWeights.SemiBold;
            d["CardTitleLineHeight"] = 19.0;
            d["CardTitleMaxHeight"] = 40.0;
            d["DescriptionFontSize"] = 14.0;
            d["DescriptionLineHeight"] = 24.0;
            d["SubLineHeight"] = 21.0;
            d["HintLineHeight"] = 18.0;
        }
        else
        {
            d["UiFont"] = new FontFamily("Segoe UI Variable Text, Segoe UI");
            d["DisplayFont"] = new FontFamily("Segoe UI Variable Display, Segoe UI Semibold, Segoe UI");
            d["BaseFontSize"] = 13.5;
            d["H1FontSize"] = 27.0;
            d["H2FontSize"] = 20.0;
            d["H3FontSize"] = 15.0;
            d["TopNavFontSize"] = 14.5;
            d["H1Weight"] = FontWeights.SemiBold;
            d["H2Weight"] = FontWeights.SemiBold;
            d["H3Weight"] = FontWeights.SemiBold;
            d["UiEmphasisWeight"] = FontWeights.SemiBold;
            d["SettingTitleWeight"] = FontWeights.Normal;
            d["ButtonWeight"] = FontWeights.Normal;
            d["AccentButtonWeight"] = FontWeights.SemiBold;
            d["PlayButtonWeight"] = FontWeights.Bold;
            d["CardTitleLineHeight"] = 18.0;
            d["CardTitleMaxHeight"] = 38.0;
            d["DescriptionFontSize"] = 14.0;
            d["DescriptionLineHeight"] = 23.0;
            d["SubLineHeight"] = 20.0;
            d["HintLineHeight"] = 17.0;
        }

        var dicts = Application.Current.Resources.MergedDictionaries;
        if (_appliedFont != null && dicts.IndexOf(_appliedFont) is var i and >= 0) dicts[i] = d;
        else dicts.Add(d);
        _appliedFont = d;
        CurrentFont = google ? "GoogleSans" : "System";
        ThemeChanged?.Invoke();
    }

    /// <summary>Применяет тему и сохраняет старые акценты только для темы, выбранной при обновлении.</summary>
    public static void ApplySettings(AppSettings settings)
    {
        var theme = Find(settings.Theme);
        settings.Theme = theme.Id;
        if (settings.ThemeAccent != null || settings.ThemeAccent2 != null)
            settings.ThemeAccentOwner ??= theme.Id;
        var def = WithSavedAccents(theme, settings);
        var dict = Build(def);
        var dicts = Application.Current.Resources.MergedDictionaries;
        var old = _applied ?? dicts.FirstOrDefault(d => d.Source != null &&
            (d.Source.OriginalString.EndsWith("Dark.xaml") || d.Source.OriginalString.EndsWith("Light.xaml")));
        if (old != null && dicts.IndexOf(old) is var i and >= 0) dicts[i] = dict; else dicts.Insert(0, dict);
        _applied = dict;
        Current = def.Id;
        CurrentDef = def;
        foreach (Window w in Application.Current.Windows) ApplyTitleBar(w);
        ThemeChanged?.Invoke();
    }

    private static string AccentOrDefault(string? hex, string fallback)
    {
        if (string.IsNullOrWhiteSpace(hex)) return fallback;
        hex = hex.Trim().ToUpperInvariant();
        if (!hex.StartsWith('#')) hex = "#" + hex;
        return hex.Length == 7 && hex.Skip(1).All(char.IsAsciiHexDigit) ? hex : fallback;
    }

    private static Color C(string hex) => (Color)ColorConverter.ConvertFromString(hex);

    private static Color Mix(Color a, Color b, double t) => Color.FromRgb(
        (byte)Math.Round(a.R + (b.R - a.R) * t), (byte)Math.Round(a.G + (b.G - a.G) * t), (byte)Math.Round(a.B + (b.B - a.B) * t));
    private static Color Alpha(Color c, byte a) => Color.FromArgb(a, c.R, c.G, c.B);
    // Относительная яркость sRGB. Учитываем также акценты из сохранённых настроек.
    private static double Luminance(Color color)
    {
        static double Linear(double v) => v <= .04045 ? v / 12.92 : Math.Pow((v + .055) / 1.055, 2.4);
        return .2126 * Linear(color.R / 255d) + .7152 * Linear(color.G / 255d) + .0722 * Linear(color.B / 255d);
    }
    private static double Ratio(Color a, Color b)
    {
        double x = Luminance(a) + .05, y = Luminance(b) + .05;
        return Math.Max(x, y) / Math.Min(x, y);
    }
    internal static Color Ink(Color fill)
    {
        var dark = C("#10141C"); var light = C("#FAFBFF");
        if (Ratio(fill, dark) >= 4.5) return dark;
        if (Ratio(fill, light) >= 4.5) return light;
        return Ratio(fill, Colors.Black) > Ratio(fill, Colors.White) ? Colors.Black : Colors.White;
    }
    private static Color Hover(Color fill) => Mix(fill, Luminance(Ink(fill)) < .5 ? Colors.White : Colors.Black, .105);
    private static Color Readable(Color color, ThemeDef t)
    {
        var paper = new List<Color> { C(t.Panel), C(t.Card), C(t.Bg), C(t.Sidebar), C(t.Panel2) };
        if (t.Gradient is { } gradient)
        {
            paper.Add(C(gradient.Middle));
            paper.Add(C(gradient.End));
        }
        var ink = C(t.Text);
        for (int i = 0; i <= 50; i++)
        {
            var candidate = Mix(color, ink, i / 50d);
            if (paper.All(p => Ratio(candidate, p) >= 4.5)) return candidate;
        }
        return ink;
    }

    private static SolidColorBrush B(Color c) { var b = new SolidColorBrush(c); b.Freeze(); return b; }
    private static LinearGradientBrush G(Point s, Point e, params (Color c, double o)[] stops)
    {
        var g = new LinearGradientBrush { StartPoint = s, EndPoint = e };
        foreach (var (c, o) in stops) g.GradientStops.Add(new GradientStop(c, o));
        g.Freeze();
        return g;
    }

    // Один непрерывный фон для панелей окна. За текстом доля цвета меньше.
    private static Brush Surface(ThemeDef theme, Color basis, double amount)
    {
        if (theme.Gradient is not { } gradient) return B(basis);
        Color Tint(string hex) => Mix(basis, C(hex), amount);
        var (start, end) = gradient.Motif switch
        {
            Motif.Tide => (new Point(.56, 0), new Point(.2, 1)),
            _ => (new Point(.04, .02), new Point(.55, 1))
        };
        return G(start, end, (Tint(theme.Sidebar), 0), (Tint(gradient.Middle), .5), (Tint(gradient.End), 1));
    }

    private static ResourceDictionary Build(ThemeDef t)
    {
        var accent = C(t.Accent); var accent2 = C(t.Accent2);
        var bg = C(t.Bg); var panel = C(t.Panel);
        var white = Colors.White;
        var d = new ResourceDictionary();
        var primary = Readable(accent, t);
        var secondary = Readable(accent2, t);

        d["BgColor"] = bg;
        d["AccentColor"] = accent;
        d["Accent2Color"] = accent2;

        d["BgBrush"] = Surface(t, bg, t.IsDark ? .61 : .58);
        d["SidebarBrush"] = Surface(t, C(t.Sidebar), 1);
        d["SettingsSurfaceBrush"] = Surface(t, panel, t.IsDark ? .23 : .19);
        d["PanelBrush"] = B(panel);
        d["Panel2Brush"] = B(C(t.Panel2));
        d["CardBrush"] = B(C(t.Card));
        d["InputBrush"] = B(C(t.Input));
        d["LineBrush"] = B(C(t.Line));
        d["HoverBrush"] = B(C(t.Hover));
        d["PressedBrush"] = B(C(t.Pressed));
        d["SelectedBrush"] = B(Mix(panel, primary, t.IsDark ? 0.15 : 0.11));
        d["TextBrush"] = B(C(t.Text));
        d["SubTextBrush"] = B(C(t.SubText));
        d["MutedBrush"] = B(C(t.Muted));
        d["AccentBrush"] = B(primary);
        d["AccentFillBrush"] = B(accent);
        d["AccentHoverBrush"] = B(Hover(accent));
        d["Accent2Brush"] = B(secondary);
        d["AccentSoftBrush"] = B(Alpha(primary, (byte)(t.IsDark ? 0x1C : 0x15)));
        d["OnAccentBrush"] = B(Ink(accent));
        d["OnAccentFillBrush"] = B(Ink(primary));
        d["OnPlayBrush"] = B(Ink(accent2));
        d["OnSecondaryBrush"] = B(Ink(secondary));
        d["OnDangerBrush"] = B(Ink(C(t.Danger)));
        d["OnWarningBrush"] = B(Ink(C(t.Warning)));
        d["DangerBrush"] = B(C(t.Danger));
        d["WarningBrush"] = B(C(t.Warning));
        d["SuccessBrush"] = B(secondary);
        d["StarBrush"] = B(C(t.Star));
        d["ShadeBrush"] = B(Alpha(bg, 0xCC));
        d["ScrollThumbBrush"] = B(C(t.ScrollThumb));
        d["ChipBrush"] = B(C(t.Chip));
        d["PlaceholderBrush"] = B(C(t.Placeholder));

        var p0 = new Point(0, 0); var p11 = new Point(1, 1);
        d["PlayBrush"] = B(accent2);
        d["PlayHoverBrush"] = B(Hover(accent2));
        d["BrandBrush"] = B(primary);
        d["CardShadeBrush"] = t.IsDark
            ? G(p0, new Point(0, 1), (Alpha(bg, 0x00), 0.35), (Alpha(bg, 0xE6), 1))
            : G(p0, new Point(0, 1), (C("#00000000"), 0.35), (C("#CC10121A"), 1));
        d["BannerFadeBrush"] = G(p0, new Point(0, 1), (Alpha(bg, (byte)(t.IsDark ? 0x33 : 0x22)), 0), (Alpha(bg, 0x99), 0.55), (Alpha(bg, 0xFF), 1));
        d["PlaceholderGradient"] = t.IsDark
            ? G(p0, p11, (Mix(bg, accent, 0.25), 0), (Mix(bg, accent2, 0.18), 1))
            : G(p0, p11, (Mix(white, accent, 0.25), 0), (Mix(white, accent2, 0.25), 1));
        d["OverlayBgBrush"] = B(C("#E6141823"));
        return d;
    }

    [DllImport("dwmapi.dll")] private static extern int DwmSetWindowAttribute(IntPtr hwnd, int attr, ref int value, int size);

    /// <summary>Тёмная/светлая системная рамка и скругления Windows 11 для окна.</summary>
    public static void ApplyTitleBar(Window w)
    {
        try
        {
            var h = new WindowInteropHelper(w).Handle;
            if (h == IntPtr.Zero) return;
            int dark = IsDark ? 1 : 0;
            DwmSetWindowAttribute(h, 20, ref dark, 4);  // DWMWA_USE_IMMERSIVE_DARK_MODE
            int round = 2;
            DwmSetWindowAttribute(h, 33, ref round, 4); // DWMWA_WINDOW_CORNER_PREFERENCE = ROUND (Win11)
        }
        catch { }
    }
}
