using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Interop;

namespace Fluo.App.Services;

public static class ThemeManager
{
    public static string Current { get; private set; } = "Dark";
    public static event Action? ThemeChanged;

    public static void Apply(string theme)
    {
        theme = theme == "Light" ? "Light" : "Dark";
        var dicts = Application.Current.Resources.MergedDictionaries;
        var old = dicts.FirstOrDefault(d => d.Source != null && (d.Source.OriginalString.EndsWith("Dark.xaml") || d.Source.OriginalString.EndsWith("Light.xaml")));
        var fresh = new ResourceDictionary { Source = new Uri($"Themes/{theme}.xaml", UriKind.Relative) };
        if (old != null) dicts[dicts.IndexOf(old)] = fresh; else dicts.Insert(0, fresh);
        Current = theme;
        foreach (Window w in Application.Current.Windows) ApplyTitleBar(w);
        ThemeChanged?.Invoke();
    }

    [DllImport("dwmapi.dll")] private static extern int DwmSetWindowAttribute(IntPtr hwnd, int attr, ref int value, int size);

    /// <summary>Тёмная/светлая системная рамка и скругления Windows 11 для окна.</summary>
    public static void ApplyTitleBar(Window w)
    {
        try
        {
            var h = new WindowInteropHelper(w).Handle;
            if (h == IntPtr.Zero) return;
            int dark = Current == "Dark" ? 1 : 0;
            DwmSetWindowAttribute(h, 20, ref dark, 4);  // DWMWA_USE_IMMERSIVE_DARK_MODE
            int round = 2;
            DwmSetWindowAttribute(h, 33, ref round, 4); // DWMWA_WINDOW_CORNER_PREFERENCE = ROUND (Win11)
        }
        catch { }
    }
}
