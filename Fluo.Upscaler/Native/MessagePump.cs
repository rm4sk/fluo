namespace Fluo.Upscaler.Native;

internal static class MessagePump
{
    // Sleeps until one of the handles is signalled, a window message arrives, or `ms` elapses
    // (the high-resolution timer gives ~1 ms precision). Then dispatches pending window messages.
    public static void Wait(HighResTimer timer, double ms, params IntPtr[] handles)
    {
        timer.Arm(ms);
        var list = new List<IntPtr>(handles.Length + 1) { timer.Handle };
        foreach (var h in handles) if (h != IntPtr.Zero) list.Add(h);
        Win32.MsgWaitForMultipleObjects((uint)list.Count, list.ToArray(), false, (uint)Math.Ceiling(ms) + 100, Win32.QS_ALLINPUT);
        Pump();
    }

    public static void Pump()
    {
        while (Win32.PeekMessageW(out var msg, IntPtr.Zero, 0, 0, Win32.PM_REMOVE))
        {
            if (msg.message == Win32.WM_QUIT) continue;
            Win32.TranslateMessage(ref msg);
            Win32.DispatchMessageW(ref msg);
        }
    }
}
