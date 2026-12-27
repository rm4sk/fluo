using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Interop;
using Fluo.Core;

namespace Fluo.App.Services;

/// <summary>
/// Лёгкий слушатель буфера обмена через Win32 AddClipboardFormatListener (WM_CLIPBOARDUPDATE).
/// Не создаёт опроса в фоне; читает текст только когда запущена игра и включён перехват буфера обмена.
/// </summary>
public sealed class ClipboardMonitor : IDisposable
{
    private const int WM_CLIPBOARDUPDATE = 0x031D;

    [DllImport("user32.dll", SetLastError = true)]
    private static extern bool AddClipboardFormatListener(IntPtr hwnd);

    [DllImport("user32.dll", SetLastError = true)]
    private static extern bool RemoveClipboardFormatListener(IntPtr hwnd);

    private HwndSource? _source;
    private IntPtr _hwnd;
    private bool _listening;

    public void Attach(Window window)
    {
        if (_listening) return;
        _hwnd = new WindowInteropHelper(window).Handle;
        if (_hwnd == IntPtr.Zero) return;
        _source = HwndSource.FromHwnd(_hwnd);
        if (_source == null) return;
        _source.AddHook(WndProc);
        _listening = AddClipboardFormatListener(_hwnd);
        if (!_listening) Log.Warn("ClipboardMonitor: AddClipboardFormatListener не удался");
    }

    private IntPtr WndProc(IntPtr hwnd, int msg, IntPtr wParam, IntPtr lParam, ref bool handled)
    {
        if (msg == WM_CLIPBOARDUPDATE)
            OnClipboardUpdated();
        return IntPtr.Zero;
    }

    private static void OnClipboardUpdated()
    {
        try
        {
            if (AppServices.Sessions == null || AppServices.Sessions.Active.Count == 0) return;
            if (AppServices.Reading == null || !AppServices.Reading.IsTrackingActive) return;
            if (!AppServices.Settings.Current.ReadingTrackClipboard) return;
            if (!Clipboard.ContainsText()) return;
            var text = Clipboard.GetText();
            if (!string.IsNullOrEmpty(text))
                AppServices.Reading.FeedClipboardText(text);
        }
        catch
        {
            // Буфер обмена может быть кратковременно заблокирован другим процессом (например, Textractor) — безопасно пропускаем
        }
    }

    public void Dispose()
    {
        if (_listening && _hwnd != IntPtr.Zero)
        {
            try { RemoveClipboardFormatListener(_hwnd); } catch { }
            _listening = false;
        }
        if (_source != null)
        {
            try { _source.RemoveHook(WndProc); } catch { }
            _source = null;
        }
    }
}
