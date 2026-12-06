using System.Runtime.InteropServices;

namespace Fluo.Core.Launch;

/// <summary>
/// Отслеживает последнюю активность пользователя для учёта простоя: клавиатура, кнопки мыши, колесо, геймпад.
/// Движение курсора НЕ считается активностью (иначе случайно задетая мышь «будила» бы учёт).
///
/// Основной источник — низкоуровневые хуки (WH_KEYBOARD_LL / WH_MOUSE_LL) в отдельном потоке с очередью сообщений.
/// Хуки не получают ввод, если активное окно запущено с правами администратора, а Fluo — без них (UIPI),
/// поэтому есть запасной способ: GetLastInputInfo изменился, а курсор остался на месте — значит, это был не сдвиг мыши.
/// Геймпады (XInput) опрашиваются по кнопкам и куркам; стики игнорируются из-за дрейфа.
/// </summary>
public sealed class InputActivityMonitor
{
    public static InputActivityMonitor Instance { get; } = new();

    private readonly object _sync = new();
    private int _users;
    private Thread? _thread;
    private uint _threadId;
    private HookProc? _kbProc, _msProc; // держим ссылки, чтобы GC не собрал делегаты
    private long _lastActivityTicks = DateTime.UtcNow.Ticks;

    // Состояние запасного опроса
    private uint _lastInputTick;
    private POINT _lastCursor;
    private bool _pollInit;
    private readonly ushort[] _padButtons = new ushort[4];
    private readonly byte[] _padTriggers = new byte[8];
    private bool _xinputMissing;

    private InputActivityMonitor() { }

    public DateTime LastActivityUtc => new(Interlocked.Read(ref _lastActivityTicks), DateTimeKind.Utc);

    public void MarkActive() => Interlocked.Exchange(ref _lastActivityTicks, DateTime.UtcNow.Ticks);

    /// <summary>Подключить потребителя (сессию). Хуки ставятся только пока есть хотя бы одна запущенная игра.</summary>
    public void Acquire()
    {
        lock (_sync)
        {
            if (_users++ > 0) return;
            MarkActive();
            var ready = new ManualResetEventSlim();
            _thread = new Thread(() => HookThread(ready)) { IsBackground = true, Name = "Fluo input hooks" };
            _thread.Start();
            ready.Wait(2000);
        }
    }

    public void Release()
    {
        lock (_sync)
        {
            if (_users == 0 || --_users > 0) return;
            if (_threadId != 0) PostThreadMessage(_threadId, WM_QUIT, IntPtr.Zero, IntPtr.Zero);
            _thread = null; _threadId = 0;
        }
    }

    /// <summary>Запасные проверки (вызывать примерно раз в секунду).</summary>
    public void Poll()
    {
        try
        {
            var lii = new LASTINPUTINFO { cbSize = (uint)Marshal.SizeOf<LASTINPUTINFO>() };
            GetCursorPos(out var cur);
            if (GetLastInputInfo(ref lii))
            {
                if (_pollInit && lii.dwTime != _lastInputTick && cur.X == _lastCursor.X && cur.Y == _lastCursor.Y)
                    MarkActive();
                _lastInputTick = lii.dwTime;
            }
            _lastCursor = cur;
            _pollInit = true;
        }
        catch { }

        if (_xinputMissing) return;
        try
        {
            for (uint i = 0; i < 4; i++)
            {
                if (XInputGetState(i, out var st) != 0) continue;
                var g = st.Gamepad;
                bool changed = g.wButtons != _padButtons[i]
                               || Math.Abs(g.bLeftTrigger - _padTriggers[i * 2]) > 30
                               || Math.Abs(g.bRightTrigger - _padTriggers[i * 2 + 1]) > 30;
                if (changed || g.wButtons != 0) MarkActive();
                _padButtons[i] = g.wButtons;
                _padTriggers[i * 2] = g.bLeftTrigger;
                _padTriggers[i * 2 + 1] = g.bRightTrigger;
            }
        }
        catch (Exception ex) when (ex is DllNotFoundException or EntryPointNotFoundException) { _xinputMissing = true; }
        catch { }
    }

    private void HookThread(ManualResetEventSlim ready)
    {
        IntPtr kb = IntPtr.Zero, ms = IntPtr.Zero;
        try
        {
            _threadId = GetCurrentThreadId();
            _kbProc = (code, w, l) =>
            {
                if (code >= 0) MarkActive();
                return CallNextHookEx(IntPtr.Zero, code, w, l);
            };
            _msProc = (code, w, l) =>
            {
                if (code >= 0 && (int)w != WM_MOUSEMOVE) MarkActive();
                return CallNextHookEx(IntPtr.Zero, code, w, l);
            };
            var mod = GetModuleHandle(null);
            kb = SetWindowsHookEx(WH_KEYBOARD_LL, _kbProc, mod, 0);
            ms = SetWindowsHookEx(WH_MOUSE_LL, _msProc, mod, 0);
            if (kb == IntPtr.Zero || ms == IntPtr.Zero)
                Log.Warn($"Хуки ввода не установлены (ошибка {Marshal.GetLastWin32Error()}), простой определяется по запасному способу");
            // Создаём очередь сообщений до сигнала готовности, чтобы WM_QUIT не потерялся
            PeekMessage(out _, IntPtr.Zero, 0, 0, 0);
            ready.Set();
            while (GetMessage(out var msg, IntPtr.Zero, 0, 0) > 0)
            {
                TranslateMessage(ref msg);
                DispatchMessage(ref msg);
            }
        }
        catch (Exception ex) { Log.Error("Поток хуков ввода", ex); ready.Set(); }
        finally
        {
            if (kb != IntPtr.Zero) UnhookWindowsHookEx(kb);
            if (ms != IntPtr.Zero) UnhookWindowsHookEx(ms);
        }
    }

    // ---------------- interop ----------------
    private delegate IntPtr HookProc(int code, IntPtr wParam, IntPtr lParam);
    private const int WH_KEYBOARD_LL = 13, WH_MOUSE_LL = 14, WM_MOUSEMOVE = 0x0200;
    private const uint WM_QUIT = 0x0012;

    [StructLayout(LayoutKind.Sequential)] private struct POINT { public int X, Y; }
    [StructLayout(LayoutKind.Sequential)] private struct MSG { public IntPtr hwnd; public uint message; public IntPtr wParam, lParam; public uint time; public POINT pt; }
    [StructLayout(LayoutKind.Sequential)] private struct LASTINPUTINFO { public uint cbSize; public uint dwTime; }
    [StructLayout(LayoutKind.Sequential)] private struct XINPUT_GAMEPAD { public ushort wButtons; public byte bLeftTrigger, bRightTrigger; public short sThumbLX, sThumbLY, sThumbRX, sThumbRY; }
    [StructLayout(LayoutKind.Sequential)] private struct XINPUT_STATE { public uint dwPacketNumber; public XINPUT_GAMEPAD Gamepad; }

    [DllImport("user32.dll", SetLastError = true)] private static extern IntPtr SetWindowsHookEx(int idHook, HookProc fn, IntPtr hMod, uint threadId);
    [DllImport("user32.dll")] private static extern bool UnhookWindowsHookEx(IntPtr hhk);
    [DllImport("user32.dll")] private static extern IntPtr CallNextHookEx(IntPtr hhk, int code, IntPtr wParam, IntPtr lParam);
    [DllImport("user32.dll")] private static extern int GetMessage(out MSG msg, IntPtr hWnd, uint min, uint max);
    [DllImport("user32.dll")] private static extern bool PeekMessage(out MSG msg, IntPtr hWnd, uint min, uint max, uint remove);
    [DllImport("user32.dll")] private static extern bool TranslateMessage(ref MSG msg);
    [DllImport("user32.dll")] private static extern IntPtr DispatchMessage(ref MSG msg);
    [DllImport("user32.dll")] private static extern bool PostThreadMessage(uint threadId, uint msg, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] private static extern bool GetLastInputInfo(ref LASTINPUTINFO lii);
    [DllImport("user32.dll")] private static extern bool GetCursorPos(out POINT pt);
    [DllImport("kernel32.dll")] private static extern uint GetCurrentThreadId();
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode)] private static extern IntPtr GetModuleHandle(string? name);
    [DllImport("xinput1_4.dll")] private static extern uint XInputGetState(uint index, out XINPUT_STATE state);
}
