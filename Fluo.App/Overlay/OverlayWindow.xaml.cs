using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Media.Animation;
using System.Windows.Threading;
using Fluo.App.Services;
using Fluo.Core.Models;
using Fluo.Core.Native;

namespace Fluo.App.Overlay;

/// <summary>
/// Плавающий оверлей поверх игры. Не активируется (WS_EX_NOACTIVATE) — фокус и ввод остаются у игры,
/// исключён из захвата экрана (WDA_EXCLUDEFROMCAPTURE) — не попадает на скриншоты и в масштабированное изображение.
/// Показывается только когда игра на переднем плане; при автоскрытии исчезает полностью
/// (без полоски и без раскрытия при наведении) и возвращается горячей клавишей «Показать/скрыть оверлей».
/// </summary>
public partial class OverlayWindow : Window
{
    private readonly GameRunState _st;
    private readonly DispatcherTimer _timer;
    private IntPtr _hwnd;
    private IntPtr _game;
    private bool _collapsed;
    private bool _dragging;
    private bool _shown;
    private DateTime _lastHover = DateTime.UtcNow;
    private DateTime _lastTopmost = DateTime.MinValue;
    private Win32.RECT _lastExclusion;
    private bool _closing;
    private int _monitorHz;

    public OverlayWindow(GameRunState st)
    {
        InitializeComponent();
        _st = st;
        DataContext = st;
        st.PropertyChanged += OnStateChanged;
        _timer = new DispatcherTimer(DispatcherPriority.Background) { Interval = TimeSpan.FromMilliseconds(150) };
        _timer.Tick += (_, _) => Tick();
        SourceInitialized += OnSourceInitialized;
        ModeBox.ItemsSource = UpscaleAlgorithms.ScaleModes.Select(m => new ModeItem(m.Id, m.Name)).ToList();
        UpdateTexts();
        Bar.Opacity = st.OverlayOpacity;
    }

    private void OnSourceInitialized(object? sender, EventArgs e)
    {
        _hwnd = new WindowInteropHelper(this).Handle;
        var ex = Win32.ExStyle(_hwnd) | Win32.WS_EX_NOACTIVATE | Win32.WS_EX_TOOLWINDOW;
        Win32.SetWindowLongPtr(_hwnd, Win32.GWL_EXSTYLE, new IntPtr(ex));
        try { Win32.SetWindowDisplayAffinity(_hwnd, Win32.WDA_EXCLUDEFROMCAPTURE); } catch { }
        Win32.ShowWindow(_hwnd, 0); // скрыт до появления окна игры
        _timer.Start();
    }

    public void AttachTo(IntPtr gameHwnd)
    {
        _game = gameHwnd;
        _monitorHz = gameHwnd != IntPtr.Zero ? DisplayInfo.RefreshRateOf(gameHwnd) : 0;
        UpdateTexts();
        Tick();
    }

    private void OnStateChanged(object? sender, PropertyChangedEventArgs e)
    {
        switch (e.PropertyName)
        {
            case nameof(GameRunState.IsUpscaling):
            case nameof(GameRunState.IsUpscaleStarting):
            case nameof(GameRunState.IsPaused):
            case nameof(GameRunState.FpsText):
            case nameof(GameRunState.MonitorHz):
                UpdateTexts();
                break;
            case nameof(GameRunState.IsPinned):
                if (_st.IsPinned) Expand();
                break;
            case nameof(GameRunState.OverlayOpacity):
                Bar.Opacity = _st.OverlayOpacity;
                break;
            case nameof(GameRunState.OverlayHiddenByUser):
                Tick();
                break;
        }
    }

    public void OnUpscaleStateChanged()
    {
        UpdateTexts();
        Reposition();
    }

    private void UpdateTexts()
    {
        if (_st.IsUpscaleStarting) { UpIcon.Text = "\uE895"; UpText.Text = "Запуск…"; }
        else if (_st.IsUpscaling && _st.IsPaused) { UpIcon.Text = "\uE769"; UpText.Text = "Пауза"; }
        else if (_st.IsUpscaling) { UpIcon.Text = "\uE73F"; UpText.Text = "Upscale ON"; }
        else { UpIcon.Text = "\uE740"; UpText.Text = "Upscale"; }

        if (_st.IsUpscaling && !string.IsNullOrEmpty(_st.FpsText))
        {
            FpsText.Text = _st.FpsText + (_st.MonitorHz > 0 ? $" · {_st.MonitorHz} Гц" : "");
            FpsBox.ToolTip = _st.FpsTooltip;
        }
        else
        {
            FpsText.Text = _monitorHz > 0 ? $"FPS — · {_monitorHz} Гц" : "FPS —";
            FpsBox.ToolTip = "Частоту кадров игры можно достоверно измерить только при включённом масштабировании (по кадрам захвата).\n" +
                             (_monitorHz > 0 ? $"Частота обновления монитора: {_monitorHz} Гц." : "");
        }
    }

    // ---------------------------------------------------------------
    private bool ForegroundOk()
    {
        var fg = Win32.GetForegroundWindow();
        if (fg == IntPtr.Zero) return false;
        if (fg == _game || fg == _hwnd) return true;
        var pid = Win32.PidOf(fg);
        if (pid == Environment.ProcessId)
        {
            // Главное окно лаунчера на переднем плане — оверлей не нужен
            var main = Application.Current.MainWindow;
            if (main != null && new WindowInteropHelper(main).Handle == fg) return false;
            return true; // диалоги/попапы лаунчера, открытые из оверлея
        }
        return _st.Session.CurrentPids.Contains(pid);
    }

    private void Tick()
    {
        if (_hwnd == IntPtr.Zero || _closing) return;
        try
        {
            bool show = !_st.OverlayHiddenByUser && _game != IntPtr.Zero && Win32.IsWindow(_game) && !Win32.IsIconic(_game) && (ForegroundOk() || AlgoPopup.IsOpen || _dragging);
            if (!show)
            {
                if (_shown || Win32.IsWindowVisible(_hwnd))
                {
                    Win32.ShowWindow(_hwnd, 0);
                    _shown = false;
                    AlgoPopup.IsOpen = false;
                    PushExclusionRect(clear: true);
                }
                return;
            }
            if (!_shown)
            {
                Win32.ShowWindow(_hwnd, Win32.SW_SHOWNOACTIVATE);
                _shown = true;
                _lastHover = DateTime.UtcNow;
                Expand();
            }

            // Автоскрытие
            Win32.GetCursorPos(out var cur);
            Win32.GetWindowRect(_hwnd, out var me);
            var hot = Inflate(me, 14, 14);
            bool hover = !_collapsed && cur.X >= hot.Left && cur.X <= hot.Right && cur.Y >= hot.Top && cur.Y <= hot.Bottom;
            if (hover) _lastHover = DateTime.UtcNow;
            Bar.Opacity = hover || AlgoPopup.IsOpen ? 1.0 : _st.OverlayOpacity;
            var s = AppServices.Settings.Current;
            // Скрытая панель при наведении не появляется — только горячей клавишей
            if (!_collapsed && !_st.IsPinned && s.OverlayAutoHide && !AlgoPopup.IsOpen && !_dragging &&
                     (DateTime.UtcNow - _lastHover).TotalSeconds > Math.Max(1, s.OverlayAutoHideSeconds))
                Collapse();

            if (!_dragging) Reposition();
            if ((DateTime.UtcNow - _lastTopmost).TotalMilliseconds > 1000)
            {
                _lastTopmost = DateTime.UtcNow;
                Win32.SetWindowPos(_hwnd, Win32.HWND_TOPMOST, 0, 0, 0, 0, Win32.SWP_NOMOVE | Win32.SWP_NOSIZE | Win32.SWP_NOACTIVATE);
            }
            PushExclusionRect();
        }
        catch { /* оверлей никогда не должен ронять лаунчер */ }
    }

    private static Win32.RECT Inflate(Win32.RECT r, int dx, int dy) =>
        new() { Left = r.Left - dx, Top = r.Top - dy, Right = r.Right + dx, Bottom = r.Bottom + dy };

    private void Collapse()
    {
        if (_collapsed) return;
        _collapsed = true;
        AlgoPopup.IsOpen = false;
        Bar.Visibility = Visibility.Collapsed;
        PushExclusionRect();
    }

    /// <summary>Панель скрыта автоскрытием (окно оверлея есть, но ничего не показывает).</summary>
    public bool IsAutoHidden => _collapsed && _shown;

    private void Expand()
    {
        if (!_collapsed) return;
        _collapsed = false;
        Bar.Visibility = Visibility.Visible;
        _lastHover = DateTime.UtcNow;
    }

    /// <summary>Опорная область: монитор при масштабировании, иначе клиентская область окна игры.</summary>
    private Win32.RECT? ReferenceRect()
    {
        if (_game == IntPtr.Zero) return null;
        if (_st.IsUpscaling) return _st.DstRect ?? Win32.MonitorRectOf(_game);
        return Win32.ClientRectOnScreen(_game);
    }

    private void Reposition()
    {
        var rr = ReferenceRect();
        if (rr == null || _hwnd == IntPtr.Zero) return;
        var r = rr.Value;
        Win32.GetWindowRect(_hwnd, out var me);
        int w = me.Width, h = me.Height, x, y;
        var set = _st.Settings;
        switch (set.OverlayPosition)
        {
            case OverlayPosition.Custom when set.OverlayX >= 0:
                x = (int)(r.Left + set.OverlayX * r.Width - w / 2.0);
                y = (int)(r.Top + set.OverlayY * r.Height);
                break;
            case OverlayPosition.TopLeft: x = r.Left + 8; y = r.Top + 2; break;
            case OverlayPosition.TopRight: x = r.Right - w - 8; y = r.Top + 2; break;
            case OverlayPosition.BottomCenter: x = r.Left + (r.Width - w) / 2; y = r.Bottom - h - 6; break;
            default: x = r.Left + (r.Width - w) / 2; y = r.Top + 2; break;
        }
        // Не выходить за пределы монитора
        var mon = Win32.MonitorRectOf(_game);
        x = Math.Clamp(x, mon.Left, Math.Max(mon.Left, mon.Right - w));
        y = Math.Clamp(y, mon.Top, Math.Max(mon.Top, mon.Bottom - h));
        if (x != me.Left || y != me.Top)
            Win32.SetWindowPos(_hwnd, Win32.HWND_TOPMOST, x, y, 0, 0, Win32.SWP_NOSIZE | Win32.SWP_NOACTIVATE);
    }

    /// <summary>Сообщает апскейлеру область оверлея, где курсор должен освобождаться для нажатий.</summary>
    public void PushExclusionRect(bool clear = false)
    {
        if (!(_st.IsUpscaling || _st.IsUpscaleStarting)) return;
        Win32.RECT r = default;
        // Скрытая панель не освобождает курсор — вся область изображения остаётся у игры
        if (!clear && _shown && !_collapsed && _hwnd != IntPtr.Zero)
        {
            Win32.GetWindowRect(_hwnd, out var me);
            r = Inflate(me, 6, 6);
        }
        if (r.Left == _lastExclusion.Left && r.Top == _lastExclusion.Top && r.Right == _lastExclusion.Right && r.Bottom == _lastExclusion.Bottom) return;
        _lastExclusion = r;
        AppServices.Upscaler.SetExclusionRects(r.Width > 0 ? new[] { (r.Left, r.Top, r.Width, r.Height) } : Array.Empty<(int, int, int, int)>());
    }

    private void OnGripDown(object sender, MouseButtonEventArgs e)
    {
        if (_st.IsPinned) return;
        _dragging = true;
        try { DragMove(); } catch { }
        _dragging = false;
        var rr = ReferenceRect();
        if (rr is { } r && r.Width > 0 && r.Height > 0)
        {
            Win32.GetWindowRect(_hwnd, out var me);
            _st.Settings.OverlayPosition = OverlayPosition.Custom;
            _st.Settings.OverlayX = Math.Clamp((me.Left + me.Width / 2.0 - r.Left) / r.Width, 0, 1);
            _st.Settings.OverlayY = Math.Clamp((me.Top - (double)r.Top) / r.Height, 0, 1);
            _st.Runtime.ApplySettingsLive(_st);
        }
    }

    private void OnFpsClick(object sender, MouseButtonEventArgs e) => _st.ShowFps = !_st.ShowFps;

    private bool _syncingPopup;

    private void OnAlgoClick(object sender, RoutedEventArgs e)
    {
        _syncingPopup = true;
        ModeBox.SelectedItem = ((IEnumerable<ModeItem>)ModeBox.ItemsSource).FirstOrDefault(m => m.Id == _st.ScaleMode);
        var profiles = _st.Profiles;
        ProfileBox.ItemsSource = profiles;
        ProfileBox.SelectedItem = profiles.FirstOrDefault(p => p.Id == _st.Profile?.Id);
        _syncingPopup = false;
        AlgoPopup.IsOpen = !AlgoPopup.IsOpen;
    }

    private void OnAlgoRadioLoaded(object sender, RoutedEventArgs e)
    {
        if (sender is RadioButton rb) rb.IsChecked = (string)rb.Tag == _st.SelectedAlgorithm;
    }

    private void OnAlgoChecked(object sender, RoutedEventArgs e)
    {
        if (sender is RadioButton { Tag: string id } && id != _st.SelectedAlgorithm) _st.SelectedAlgorithm = id;
    }

    private void OnModeChanged(object sender, SelectionChangedEventArgs e)
    {
        if (_syncingPopup || ModeBox.SelectedItem == null) return;
        string id = ((ModeItem)ModeBox.SelectedItem).Id;
        if (id != _st.ScaleMode) _st.ScaleMode = id;
    }

    private void OnProfileChanged(object sender, SelectionChangedEventArgs e)
    {
        if (_syncingPopup || ProfileBox.SelectedItem is not UpscaleProfile p || p.Id == _st.Profile?.Id) return;
        _st.Profile = p;
    }

    public void FlashScreenshot()
    {
        var anim = new DoubleAnimation(0.7, 0, TimeSpan.FromMilliseconds(350));
        Flash.BeginAnimation(OpacityProperty, anim);
    }

    public void ForceShow()
    {
        _st.OverlayHiddenByUser = false;
        Expand();
        Tick();
    }

    public void UpdateVisibilityNow() => Tick();

    public void CloseOverlay()
    {
        _closing = true;
        _timer.Stop();
        _st.PropertyChanged -= OnStateChanged;
        try { Close(); } catch { }
    }
}

/// <summary>Частота обновления монитора, на котором находится окно.</summary>
internal static class DisplayInfo
{
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private struct MONITORINFOEX
    {
        public int cbSize;
        public Win32.RECT rcMonitor, rcWork;
        public uint dwFlags;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string szDevice;
    }

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private struct DEVMODE
    {
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string dmDeviceName;
        public short dmSpecVersion, dmDriverVersion, dmSize, dmDriverExtra;
        public int dmFields;
        public int dmPositionX, dmPositionY, dmDisplayOrientation, dmDisplayFixedOutput;
        public short dmColor, dmDuplex, dmYResolution, dmTTOption, dmCollate;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string dmFormName;
        public short dmLogPixels;
        public int dmBitsPerPel, dmPelsWidth, dmPelsHeight, dmDisplayFlags, dmDisplayFrequency;
        public int dmICMMethod, dmICMIntent, dmMediaType, dmDitherType, dmReserved1, dmReserved2, dmPanningWidth, dmPanningHeight;
    }

    [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern bool GetMonitorInfo(IntPtr hMon, ref MONITORINFOEX mi);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern bool EnumDisplaySettings(string device, int mode, ref DEVMODE dm);

    public static int RefreshRateOf(IntPtr hwnd)
    {
        try
        {
            var mon = Win32.MonitorFromWindow(hwnd, Win32.MONITOR_DEFAULTTONEAREST);
            var mi = new MONITORINFOEX { cbSize = Marshal.SizeOf<MONITORINFOEX>() };
            if (!GetMonitorInfo(mon, ref mi)) return 0;
            var dm = new DEVMODE { dmSize = (short)Marshal.SizeOf<DEVMODE>() };
            return EnumDisplaySettings(mi.szDevice, -1, ref dm) ? dm.dmDisplayFrequency : 0;
        }
        catch { return 0; }
    }
}


public sealed record ModeItem(string Id, string Name);
