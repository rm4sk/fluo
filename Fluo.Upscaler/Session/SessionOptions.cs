using Fluo.Upscaler.Rendering;

namespace Fluo.Upscaler.Session;

internal sealed class SessionOptions
{
    public IntPtr Hwnd;
    public string Algorithm = "fsr";
    public float Sharpness = 0.3f;
    public ScaleMode ScaleMode = ScaleMode.Fit;
    public string CaptureMethod = "auto";     // auto | wgc | gdi
    public bool DrawCursor = true;
    public bool CursorCapture = true;
    public bool AdjustCursorSpeed = true;
    public bool VSync = true;
    public HashSet<uint> FriendlyPids = new();
    public int TargetWidth;                   // 0 = whole monitor
    public int TargetHeight;
    public bool IgnoreFocus;                  // --demo: never pause on focus loss

    public SessionOptions Clone()
    {
        var c = (SessionOptions)MemberwiseClone();
        c.FriendlyPids = new HashSet<uint>(FriendlyPids);
        return c;
    }
}

internal interface ISessionEvents
{
    void Started(SessionInfo info);
    void Stats(double captureFps, double presentFps, double monitorHz, double frameTimeMs);
    void Paused(string reason);
    void Resumed();
    void Error(string message, bool fatal);
    void Log(string level, string message);
}

internal sealed record SessionInfo(int SrcWidth, int SrcHeight, int DstX, int DstY, int DstWidth, int DstHeight,
    int MonitorX, int MonitorY, int MonitorWidth, int MonitorHeight, string CaptureMethod, string Algorithm);

internal sealed class SessionStopException : Exception
{
    public string Reason { get; }
    public SessionStopException(string reason, string message) : base(message) { Reason = reason; }
}
