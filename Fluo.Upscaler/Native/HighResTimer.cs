namespace Fluo.Upscaler.Native;

// One-shot waitable timer with ~1 ms precision (CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, Win10 1803+),
// used as an extra handle in MsgWaitForMultipleObjects instead of coarse 15.6 ms timeouts / timeBeginPeriod.
internal sealed class HighResTimer : IDisposable
{
    private const uint CREATE_WAITABLE_TIMER_HIGH_RESOLUTION = 0x2;
    private const uint TIMER_ALL_ACCESS = 0x1F0003;
    public IntPtr Handle { get; private set; }

    public HighResTimer()
    {
        Handle = Win32.CreateWaitableTimerExW(IntPtr.Zero, IntPtr.Zero, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS);
        if (Handle == IntPtr.Zero)
            Handle = Win32.CreateWaitableTimerExW(IntPtr.Zero, IntPtr.Zero, 0, TIMER_ALL_ACCESS);
        if (Handle == IntPtr.Zero) throw new InvalidOperationException("CreateWaitableTimerEx failed");
    }

    public void Arm(double milliseconds)
    {
        long due = -(long)Math.Max(1, milliseconds * 10000.0); // relative, 100 ns units
        Win32.SetWaitableTimer(Handle, ref due, 0, IntPtr.Zero, IntPtr.Zero, false);
    }

    // Blocking sleep with ~1 ms precision.
    public void Sleep(double milliseconds)
    {
        Arm(milliseconds);
        Win32.MsgWaitForMultipleObjects(1, new[] { Handle }, false, (uint)Math.Ceiling(milliseconds) + 50, 0);
    }

    public void Dispose()
    {
        if (Handle != IntPtr.Zero) { Win32.CloseHandle(Handle); Handle = IntPtr.Zero; }
    }
}
