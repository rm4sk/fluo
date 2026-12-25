using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Interop;
using System.Windows.Media;

namespace Fluo.App.Services;

/// <summary>Палитра готовой темы. Производные цвета (наведение, выделение, градиенты) вычисляются из неё.</summary>
public sealed record ThemeDef(
    string Id, string Name, bool IsDark,
    string Bg, string Sidebar, string Panel, string Panel2, string Card, string Input,
    string Line, string Hover, string Pressed,
    string Text, string SubText, string Muted,
    string Accent, string Accent2,
    string Danger, string Warning, string Star, string ScrollThumb, string Chip, string Placeholder);

/// <summary>
/// Темы оформления: 12 готовых палитр (в т.ч. AMOLED и темы в стиле Discord) + пользовательские акцентные цвета поверх любой из них.
/// Словарь цветов собирается в коде и подменяет тему в ресурсах приложения; элементы используют DynamicResource
/// и перекрашиваются сразу, без перезапуска.
/// </summary>
public static class ThemeManager
{
    public static readonly IReadOnlyList<ThemeDef> Themes = new[]
    {
        new ThemeDef("Dark", "Тёмная", true,
            "#0D0F15", "#11141C", "#161A24", "#1C2130", "#1E2333", "#141823", "#262C3D", "#232A3C", "#2B3349",
            "#ECEEF5", "#A3AAC0", "#6B7390", "#8B7BFF", "#3DE6C0",
            "#FF5C7A", "#FFC857", "#FFC857", "#39405A", "#242A3D", "#1A1F2D"),
        new ThemeDef("Amoled", "AMOLED", true,
            "#000000", "#000000", "#0A0A0C", "#111114", "#121216", "#08080A", "#1F1F25", "#18181D", "#222229",
            "#F2F2F5", "#A0A3B1", "#62656F", "#8B7BFF", "#3DE6C0",
            "#FF5C7A", "#FFC857", "#FFC857", "#2A2A31", "#17171C", "#0E0E12"),
        new ThemeDef("Midnight", "Полночь", true,
            "#0B1220", "#0E1626", "#121C2E", "#172338", "#19263C", "#0F1828", "#22314A", "#1C2A42", "#24344F",
            "#E8EEF8", "#9FB0C8", "#64748F", "#4F9DFF", "#5EEAD4",
            "#FF6B81", "#FFC857", "#FFC857", "#2E3F5C", "#1D2B44", "#152036"),
        new ThemeDef("Sakura", "Сакура", true,
            "#140D12", "#1A1017", "#20141C", "#281A23", "#2A1B25", "#1A1117", "#3A2533", "#2E1E29", "#382432",
            "#F7ECF2", "#C9A9BA", "#8A6B7C", "#FF7EB6", "#C9A0FF",
            "#FF5C7A", "#FFC857", "#FFC857", "#4A3040", "#2E1D28", "#22151D"),
        new ThemeDef("Forest", "Лес", true,
            "#0C130F", "#0F1813", "#131E18", "#18261E", "#1A2920", "#0F1813", "#233629", "#1D2E24", "#25392D",
            "#EAF3EC", "#A4BBAB", "#6A8270", "#4ADE80", "#A3E635",
            "#FF6B6B", "#FACC15", "#FACC15", "#2F4636", "#1D2E24", "#16221B"),
        new ThemeDef("Sunset", "Закат", true,
            "#15100D", "#1A1410", "#211913", "#2A2018", "#2C221A", "#1A140F", "#3B2E22", "#30251C", "#3A2D22",
            "#F8EFE6", "#CDB8A2", "#8E7A66", "#FF8A4C", "#FFB347",
            "#FF5C5C", "#FFD166", "#FFD166", "#4A3A2C", "#30251C", "#241C15"),
        new ThemeDef("Light", "Светлая", false,
            "#F2F3F8", "#E9EBF3", "#FFFFFF", "#F7F8FC", "#FFFFFF", "#FFFFFF", "#DADDE8", "#E3E6F0", "#D6DAE8",
            "#1A1D29", "#4F566E", "#8A90A6", "#6C5CE7", "#14B8A6",
            "#E5395B", "#D99A06", "#F0A500", "#C3C8D8", "#E8EAF3", "#E4E6F0"),
        new ThemeDef("Sepia", "Сепия", false,
            "#F4EFE6", "#ECE4D6", "#FBF8F2", "#F6F1E8", "#FBF8F2", "#FFFDF9", "#DDD3C2", "#E8DFCF", "#DED3C0",
            "#2B2419", "#5E5242", "#958871", "#B5651D", "#2F8F83",
            "#D64545", "#C98A06", "#E09A00", "#CDBFA8", "#EAE1D2", "#E6DDCC"),
        new ThemeDef("DiscordLight", "Discord Light", false,
            "#FBFBFB", "#F2F3F5", "#FFFFFF", "#F2F3F5", "#FFFFFF", "#FFFFFF", "#E3E5E8", "#E6E8EC", "#D9DCE2",
            "#2E3338", "#4E5058", "#6D6F78", "#5865F2", "#2DC770",
            "#DA373C", "#C78A00", "#F0B232", "#C4C9CE", "#E3E5E8", "#EBEDEF"),
        new ThemeDef("DiscordAsh", "Discord Ash", true,
            "#323339", "#2C2D32", "#36373E", "#3B3C44", "#383941", "#27282D", "#454751", "#40424B", "#4A4C56",
            "#F2F3F5", "#B5BAC1", "#949BA4", "#727DF6", "#43D17A",
            "#F23F43", "#F0B232", "#F0B232", "#52545E", "#42444E", "#2B2D31"),
        new ThemeDef("DiscordDark", "Discord Dark", true,
            "#1A1A1E", "#121214", "#202024", "#242429", "#222327", "#141417", "#2E2E35", "#2A2A31", "#33333C",
            "#F2F3F5", "#B5BAC1", "#82858F", "#6975F5", "#43D17A",
            "#F23F43", "#F0B232", "#F0B232", "#3A3B43", "#2B2B33", "#16161A"),
        new ThemeDef("DiscordOnyx", "Discord Onyx", true,
            "#000000", "#070709", "#0C0C0E", "#131316", "#111114", "#09090B", "#1E1E24", "#1A1A20", "#23232A",
            "#ECEEF0", "#A9ADB6", "#747780", "#5865F2", "#43D17A",
            "#F23F43", "#F0B232", "#F0B232", "#2B2B33", "#17171C", "#0E0E12"),
    };

    /// <summary>Готовые акцентные цвета для быстрого выбора в редакторе.</summary>
    public static readonly IReadOnlyList<string> AccentSwatches = new[]
    {
        "#8B7BFF", "#5865F2", "#4F9DFF", "#22C3EE", "#3DE6C0", "#4ADE80", "#A3E635",
        "#FACC15", "#FF8A4C", "#FF5C7A", "#FF7EB6", "#C9A0FF", "#E8EAF2",
    };

    public static string Current { get; private set; } = "Dark";
    public static string CurrentFont { get; private set; } = "System";
    public static ThemeDef CurrentDef { get; private set; } = Themes[0];
    public static bool IsDark => CurrentDef.IsDark;
    public static event Action? ThemeChanged;

    private static ResourceDictionary? _applied;
    private static ResourceDictionary? _appliedFont;

    public static ThemeDef Find(string? id) => Themes.FirstOrDefault(t => t.Id == id) ?? Themes[0];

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
            d["H1FontSize"] = 29.0;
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
            d["H1FontSize"] = 30.0;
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

    /// <summary>Применяет тему; accent/accent2 — пользовательские цвета (#RRGGBB) или null для цветов темы.</summary>
    public static void Apply(string? theme, string? accent = null, string? accent2 = null)
    {
        var def = Find(theme);
        var dict = Build(def, ParseOr(accent, def.Accent), ParseOr(accent2, def.Accent2));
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

    public static bool TryParse(string? hex, out Color c)
    {
        c = default;
        if (string.IsNullOrWhiteSpace(hex)) return false;
        hex = hex.Trim();
        if (!hex.StartsWith('#')) hex = "#" + hex;
        if (hex.Length != 7) return false;
        try { c = (Color)ColorConverter.ConvertFromString(hex); return true; }
        catch { return false; }
    }

    public static string ToHex(Color c) => $"#{c.R:X2}{c.G:X2}{c.B:X2}";

    private static Color ParseOr(string? hex, string fallback) => TryParse(hex, out var c) ? c : C(fallback);
    private static Color C(string hex) => (Color)ColorConverter.ConvertFromString(hex);

    private static Color Mix(Color a, Color b, double t) => Color.FromRgb(
        (byte)Math.Round(a.R + (b.R - a.R) * t), (byte)Math.Round(a.G + (b.G - a.G) * t), (byte)Math.Round(a.B + (b.B - a.B) * t));
    private static Color Alpha(Color c, byte a) => Color.FromArgb(a, c.R, c.G, c.B);
    private static double Luma(Color c) => (0.2126 * c.R + 0.7152 * c.G + 0.0722 * c.B) / 255.0;

    private static SolidColorBrush B(Color c) { var b = new SolidColorBrush(c); b.Freeze(); return b; }
    private static LinearGradientBrush G(Point s, Point e, params (Color c, double o)[] stops)
    {
        var g = new LinearGradientBrush { StartPoint = s, EndPoint = e };
        foreach (var (c, o) in stops) g.GradientStops.Add(new GradientStop(c, o));
        g.Freeze();
        return g;
    }

    private static ResourceDictionary Build(ThemeDef t, Color accent, Color accent2)
    {
        var bg = C(t.Bg); var panel = C(t.Panel);
        var white = Colors.White; var black = Colors.Black;
        var d = new ResourceDictionary();

        d["BgColor"] = bg;
        d["AccentColor"] = accent;
        d["Accent2Color"] = accent2;

        d["BgBrush"] = B(bg);
        d["SidebarBrush"] = B(C(t.Sidebar));
        d["PanelBrush"] = B(panel);
        d["Panel2Brush"] = B(C(t.Panel2));
        d["CardBrush"] = B(C(t.Card));
        d["InputBrush"] = B(C(t.Input));
        d["LineBrush"] = B(C(t.Line));
        d["HoverBrush"] = B(C(t.Hover));
        d["PressedBrush"] = B(C(t.Pressed));
        d["SelectedBrush"] = B(t.IsDark ? Mix(panel, accent, 0.22) : Mix(white, accent, 0.18));
        d["TextBrush"] = B(C(t.Text));
        d["SubTextBrush"] = B(C(t.SubText));
        d["MutedBrush"] = B(C(t.Muted));
        d["AccentBrush"] = B(accent);
        d["AccentHoverBrush"] = B(Mix(accent, white, t.IsDark ? 0.15 : 0.12));
        d["Accent2Brush"] = B(accent2);
        d["AccentSoftBrush"] = B(Alpha(accent, (byte)(t.IsDark ? 0x2A : 0x22)));
        d["OnAccentBrush"] = B(Luma(accent) > 0.62 ? C("#111318") : white);
        d["DangerBrush"] = B(C(t.Danger));
        d["WarningBrush"] = B(C(t.Warning));
        d["SuccessBrush"] = B(t.IsDark ? accent2 : Mix(accent2, black, 0.15));
        d["StarBrush"] = B(C(t.Star));
        d["ShadeBrush"] = B(Alpha(bg, 0xCC));
        d["ScrollThumbBrush"] = B(C(t.ScrollThumb));
        d["ChipBrush"] = B(C(t.Chip));
        d["PlaceholderBrush"] = B(C(t.Placeholder));

        var p0 = new Point(0, 0); var p11 = new Point(1, 1);
        d["PlayBrush"] = G(p0, p11, (accent2, 0), (Mix(accent2, black, 0.22), 1));
        d["PlayHoverBrush"] = G(p0, p11, (Mix(accent2, white, 0.15), 0), (Mix(accent2, black, 0.12), 1));
        d["BrandBrush"] = G(p0, new Point(1, 0), (accent2, 0), (accent, 1));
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
