using Vortice.Direct3D11;

namespace Fluo.Upscaler.Capture;

// A capture source keeps the latest CLIENT-AREA image of the game window in its own BGRA8 texture.
internal interface ICaptureSource : IDisposable
{
    string Method { get; }                    // "wgc" | "gdi"
    IntPtr FrameEventHandle { get; }          // signalled when a new frame may be available
    ID3D11Texture2D? Texture { get; }         // client-area image (valid after the first successful Poll)
    ID3D11ShaderResourceView? Srv { get; }
    int Width { get; }
    int Height { get; }
    bool SourceClosed { get; }
    bool Paused { get; set; }                 // GDI: stop grabbing while the output is hidden

    // Called on the render thread. Returns true if a NEW frame was copied into Texture.
    bool Poll();
}
