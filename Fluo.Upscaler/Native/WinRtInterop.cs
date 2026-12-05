using System.Runtime.InteropServices;
using Vortice.Direct3D11;
using Vortice.DXGI;
using Windows.Graphics.Capture;
using Windows.Graphics.DirectX.Direct3D11;
using WinRT;

namespace Fluo.Upscaler.Native;

// Classic-COM <-> WinRT glue for Windows.Graphics.Capture, done with raw vtable calls
// (no [ComImport] to avoid mixing built-in COM interop with CsWinRT).
internal static unsafe class WinRtInterop
{
    private static readonly Guid IID_IGraphicsCaptureItemInterop = new("3628E81B-3CAC-4C60-B7F4-23CE0E0C3356");
    private static readonly Guid IID_IGraphicsCaptureItem = new("79C3F95B-31F7-4EC2-A464-632EF5D30760");
    private static readonly Guid IID_IDirect3DDxgiInterfaceAccess = new("A9B3D012-3DF2-4EE3-B8D1-8695F457D3C1");
    private static readonly Guid IID_IGraphicsCaptureSession3 = new("F2CDD966-22AE-5EA1-9596-3A289344C3BE");

    private static bool _roInit;

    public static void EnsureRoInitialized()
    {
        if (_roInit) return;
        _roInit = true;
        try { Win32.RoInitialize(1 /* RO_INIT_MULTITHREADED */); } catch { /* already initialized in another mode — fine */ }
    }

    public static GraphicsCaptureItem CreateItemForWindow(IntPtr hwnd)
    {
        EnsureRoInitialized();
        const string cls = "Windows.Graphics.Capture.GraphicsCaptureItem";
        Marshal.ThrowExceptionForHR(Win32.WindowsCreateString(cls, cls.Length, out var hs));
        IntPtr factory = IntPtr.Zero, itemPtr = IntPtr.Zero;
        try
        {
            var iid = IID_IGraphicsCaptureItemInterop;
            Marshal.ThrowExceptionForHR(Win32.RoGetActivationFactory(hs, ref iid, out factory));
            // IGraphicsCaptureItemInterop: [3] CreateForWindow(HWND, REFIID, void**), [4] CreateForMonitor
            var fn = (delegate* unmanaged[Stdcall]<IntPtr, IntPtr, Guid*, IntPtr*, int>)(*(*(void***)factory + 3));
            var itemIid = IID_IGraphicsCaptureItem;
            int hr = fn(factory, hwnd, &itemIid, &itemPtr);
            Marshal.ThrowExceptionForHR(hr);
            return GraphicsCaptureItem.FromAbi(itemPtr); // FromAbi AddRefs
        }
        finally
        {
            if (itemPtr != IntPtr.Zero) Marshal.Release(itemPtr);
            if (factory != IntPtr.Zero) Marshal.Release(factory);
            Win32.WindowsDeleteString(hs);
        }
    }

    public static IDirect3DDevice CreateWinRtDevice(ID3D11Device device)
    {
        using var dxgi = device.QueryInterface<IDXGIDevice>();
        Marshal.ThrowExceptionForHR(Win32.CreateDirect3D11DeviceFromDXGIDevice(dxgi.NativePointer, out var inspectable));
        try { return MarshalInterface<IDirect3DDevice>.FromAbi(inspectable); }
        finally { Marshal.Release(inspectable); }
    }

    // IDirect3DSurface (WinRT) -> ID3D11Texture2D (caller owns and must Dispose).
    public static ID3D11Texture2D GetTexture(IDirect3DSurface surface)
    {
        IntPtr unk = MarshalInspectable<object>.FromManaged(surface);
        IntPtr access = IntPtr.Zero;
        try
        {
            var iid = IID_IDirect3DDxgiInterfaceAccess;
            Marshal.ThrowExceptionForHR(Marshal.QueryInterface(unk, ref iid, out access));
            // IDirect3DDxgiInterfaceAccess: [3] GetInterface(REFIID, void**)
            var fn = (delegate* unmanaged[Stdcall]<IntPtr, Guid*, IntPtr*, int>)(*(*(void***)access + 3));
            Guid texIid = typeof(ID3D11Texture2D).GUID;
            IntPtr tex;
            Marshal.ThrowExceptionForHR(fn(access, &texIid, &tex));
            return new ID3D11Texture2D(tex);
        }
        finally
        {
            if (access != IntPtr.Zero) Marshal.Release(access);
            if (unk != IntPtr.Zero) Marshal.Release(unk);
        }
    }

    // GraphicsCaptureSession.IsBorderRequired = false (Windows 11+). On Windows 10 the interface is missing -> returns false.
    private static bool _borderlessRequested;

    // GraphicsCaptureAccess.RequestAccessAsync(Borderless) (Windows 11). Unpackaged apps are granted immediately;
    // the async operation is fire-and-forget. Missing on Windows 10 -> silently ignored.
    private static void RequestBorderlessAccess()
    {
        if (_borderlessRequested) return;
        _borderlessRequested = true;
        const string cls = "Windows.Graphics.Capture.GraphicsCaptureAccess";
        if (Win32.WindowsCreateString(cls, cls.Length, out var hs) != 0) return;
        IntPtr factory = IntPtr.Zero, op = IntPtr.Zero;
        try
        {
            var iid = new Guid("743ED370-06EC-5040-A58A-901F0F757095"); // IGraphicsCaptureAccessStatics
            if (Win32.RoGetActivationFactory(hs, ref iid, out factory) != 0 || factory == IntPtr.Zero) return;
            // IInspectable (6 slots), then [6] RequestAccessAsync(GraphicsCaptureAccessKind, IAsyncOperation**)
            var fn = (delegate* unmanaged[Stdcall]<IntPtr, int, IntPtr*, int>)(*(*(void***)factory + 6));
            fn(factory, 0 /* Borderless */, &op);
        }
        catch { }
        finally
        {
            if (op != IntPtr.Zero) Marshal.Release(op);
            if (factory != IntPtr.Zero) Marshal.Release(factory);
            Win32.WindowsDeleteString(hs);
        }
    }

    public static bool TryDisableBorder(GraphicsCaptureSession session)
    {
        IntPtr unk = IntPtr.Zero, s3 = IntPtr.Zero;
        try
        {
            RequestBorderlessAccess();
            unk = MarshalInspectable<object>.FromManaged(session);
            var iid = IID_IGraphicsCaptureSession3;
            if (Marshal.QueryInterface(unk, ref iid, out s3) != 0 || s3 == IntPtr.Zero) return false;
            // IInspectable (6 slots), then [6] get_IsBorderRequired, [7] put_IsBorderRequired(boolean)
            var put = (delegate* unmanaged[Stdcall]<IntPtr, byte, int>)(*(*(void***)s3 + 7));
            return put(s3, 0) == 0;
        }
        catch { return false; }
        finally
        {
            if (s3 != IntPtr.Zero) Marshal.Release(s3);
            if (unk != IntPtr.Zero) Marshal.Release(unk);
        }
    }
}
