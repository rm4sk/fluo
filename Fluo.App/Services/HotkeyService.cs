using System.Runtime.InteropServices;
using System.Windows.Interop;
using Fluo.Core;
using Fluo.Core.Models;

namespace Fluo.App.Services;

/// <summary>Глобальные горячие клавиши через RegisterHotKey (скрытое message-only окно).</summary>
public sealed class HotkeyService : IDisposable
{
    [DllImport("user32.dll", SetLastError = true)] private static extern bool RegisterHotKey(IntPtr hWnd, int id, uint mods, uint vk);
    [DllImport("user32.dll")] private static extern bool UnregisterHotKey(IntPtr hWnd, int id);

    private const int WM_HOTKEY = 0x0312;
    private const uint MOD_NOREPEAT = 0x4000;
    private readonly HwndSource _source;
    private readonly Dictionary<int, HotkeyAction> _registered = new();

    public event Action<HotkeyAction>? Pressed;

    public HotkeyService()
    {
        var p = new HwndSourceParameters("FluoHotkeys") { ParentWindow = new IntPtr(-3), Width = 0, Height = 0, WindowStyle = 0 }; // HWND_MESSAGE
        _source = new HwndSource(p);
        _source.AddHook(WndProc);
    }

    private IntPtr WndProc(IntPtr hwnd, int msg, IntPtr wParam, IntPtr lParam, ref bool handled)
    {
        if (msg == WM_HOTKEY && _registered.TryGetValue(wParam.ToInt32(), out var a))
        {
            handled = true;
            try { Pressed?.Invoke(a); } catch (Exception ex) { Log.Error("Hotkey handler", ex); }
        }
        return IntPtr.Zero;
    }

    public void UnregisterAll()
    {
        foreach (var id in _registered.Keys) UnregisterHotKey(_source.Handle, id);
        _registered.Clear();
    }

    /// <summary>Регистрирует набор. Возвращает список сочетаний, которые заняты другими программами.</summary>
    public List<string> Apply(HotkeySet set, bool enabled)
    {
        UnregisterAll();
        var failed = new List<string>();
        if (!enabled) return failed;
        int id = 1;
        foreach (var a in Enum.GetValues<HotkeyAction>())
        {
            var hk = set.Get(a);
            if (hk.IsEmpty || !hk.Enabled) continue;
            if (RegisterHotKey(_source.Handle, id, (uint)hk.Modifiers | MOD_NOREPEAT, (uint)hk.Key))
                _registered[id++] = a;
            else
                failed.Add($"{hk} ({HotkeySet.ActionName(a)})");
        }
        if (failed.Count > 0) Log.Warn("Не удалось зарегистрировать горячие клавиши: " + string.Join(", ", failed));
        return failed;
    }

    /// <summary>Проверка, свободно ли сочетание в системе (пробная регистрация).</summary>
    public bool IsAvailable(Hotkey hk)
    {
        if (hk.IsEmpty) return true;
        const int probeId = 0xBFFE;
        if (!RegisterHotKey(_source.Handle, probeId, (uint)hk.Modifiers | MOD_NOREPEAT, (uint)hk.Key)) return false;
        UnregisterHotKey(_source.Handle, probeId);
        return true;
    }

    public void Dispose()
    {
        UnregisterAll();
        _source.Dispose();
    }
}
