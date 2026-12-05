using System.Runtime.InteropServices;
using Fluo.Upscaler.Native;

namespace Fluo.Upscaler.Output;

// Fullscreen click-through output window (raw Win32). Never activates, never receives input:
// WS_EX_TRANSPARENT|WS_EX_LAYERED makes all mouse input fall through to the game window beneath.
internal sealed class OutputWindow : IDisposable
{
    private const string ClassName = "FluoUpscalerOutput";
    private static WndProc? s_proc;          // keep the delegate alive for the lifetime of the process
    private static bool s_registered;

    public IntPtr Hwnd { get; private set; }
    public RECT Bounds { get; private set; }
    public bool Visible { get; private set; }

    public OutputWindow(RECT bounds)
    {
        EnsureClass();
        int ex = Win32.WS_EX_TOPMOST | Win32.WS_EX_LAYERED | Win32.WS_EX_TRANSPARENT | Win32.WS_EX_NOACTIVATE | Win32.WS_EX_TOOLWINDOW;
        Hwnd = Win32.CreateWindowExW(ex, ClassName, "Fluo Upscaler", Win32.WS_POPUP,
            bounds.Left, bounds.Top, bounds.Width, bounds.Height, IntPtr.Zero, IntPtr.Zero, Win32.GetModuleHandleW(null), IntPtr.Zero);
        if (Hwnd == IntPtr.Zero) throw new InvalidOperationException("CreateWindowEx failed: " + Marshal.GetLastWin32Error());
        Win32.SetLayeredWindowAttributes(Hwnd, 0, 255, Win32.LWA_ALPHA);
        Bounds = bounds;
    }

    private static void EnsureClass()
    {
        if (s_registered) return;
        s_proc = WndProcImpl;
        var wc = new WNDCLASSEXW
        {
            cbSize = (uint)Marshal.SizeOf<WNDCLASSEXW>(),
            lpfnWndProc = Marshal.GetFunctionPointerForDelegate(s_proc),
            hInstance = Win32.GetModuleHandleW(null),
            hCursor = IntPtr.Zero,
            hbrBackground = IntPtr.Zero,
            lpszClassName = Marshal.StringToHGlobalUni(ClassName), // intentionally never freed (class lives for the process)
        };
        if (Win32.RegisterClassExW(ref wc) == 0)
        {
            int err = Marshal.GetLastWin32Error();
            if (err != 1410 /* ERROR_CLASS_ALREADY_EXISTS */) throw new InvalidOperationException("RegisterClassEx failed: " + err);
        }
        s_registered = true;
    }

    private static IntPtr WndProcImpl(IntPtr hwnd, uint msg, IntPtr w, IntPtr l)
    {
        try
        {
            switch (msg)
            {
                case Win32.WM_NCHITTEST: return new IntPtr(Win32.HTTRANSPARENT);
                case Win32.WM_MOUSEACTIVATE: return new IntPtr(Win32.MA_NOACTIVATE);
                case Win32.WM_ERASEBKGND: return new IntPtr(1);
                case Win32.WM_CLOSE: return IntPtr.Zero; // only we destroy this window
            }
            return Win32.DefWindowProcW(hwnd, msg, w, l);
        }
        catch { return IntPtr.Zero; } // exceptions must never cross the native boundary
    }

    public void Move(RECT bounds)
    {
        Bounds = bounds;
        Win32.SetWindowPos(Hwnd, Win32.HWND_TOPMOST, bounds.Left, bounds.Top, bounds.Width, bounds.Height, Win32.SWP_NOACTIVATE);
    }

    public void Show()
    {
        if (Visible) return;
        Win32.SetWindowPos(Hwnd, Win32.HWND_TOPMOST, Bounds.Left, Bounds.Top, Bounds.Width, Bounds.Height, Win32.SWP_NOACTIVATE | Win32.SWP_SHOWWINDOW);
        Win32.ShowWindow(Hwnd, Win32.SW_SHOWNA);
        Visible = true;
    }

    public void Hide()
    {
        if (!Visible) return;
        Win32.ShowWindow(Hwnd, Win32.SW_HIDE);
        Visible = false;
    }

    public void Dispose()
    {
        if (Hwnd != IntPtr.Zero)
        {
            Win32.DestroyWindow(Hwnd);
            Hwnd = IntPtr.Zero;
        }
    }
}
