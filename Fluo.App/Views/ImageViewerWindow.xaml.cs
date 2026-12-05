using System.Windows;
using System.Windows.Input;
using Fluo.App.Services;
using Fluo.App.ViewModels;

namespace Fluo.App.Views;

/// <summary>Просмотр скриншотов: переключение стрелками, масштаб колесом, перетаскивание, полноэкранный режим.</summary>
public partial class ImageViewerWindow : Window
{
    private readonly List<ScreenshotItem> _items;
    private int _index;
    private Point? _dragStart;
    private Point _panStart;
    private WindowState _prevState;
    private bool _fullscreen;

    public ImageViewerWindow(List<ScreenshotItem> items, int index)
    {
        InitializeComponent();
        _items = items;
        _index = Math.Clamp(index, 0, Math.Max(0, items.Count - 1));
        Loaded += (_, _) => { Show(_index); Focus(); };
    }

    private async void Show(int i)
    {
        if (_items.Count == 0) { Close(); return; }
        _index = (i + _items.Count) % _items.Count;
        var it = _items[_index];
        ResetZoom();
        Caption.Text = it.DateText;
        Info.Text = $"{it.Info} · {System.IO.Path.GetFileName(it.Path)}";
        Counter.Text = $"{_index + 1} / {_items.Count}";
        PrevBtn.Visibility = NextBtn.Visibility = _items.Count > 1 ? Visibility.Visible : Visibility.Collapsed;
        Img.Source = it.Thumb; // мгновенно — миниатюра, затем полное изображение
        var full = await ImageLoader.LoadAsync(it.Path, 0);
        if (_items.Count > 0 && _items[_index] == it && full != null) Img.Source = full;
    }

    private void ResetZoom()
    {
        Scale.ScaleX = Scale.ScaleY = 1;
        Pan.X = Pan.Y = 0;
    }

    private void OnKey(object sender, KeyEventArgs e)
    {
        switch (e.Key)
        {
            case Key.Escape: if (_fullscreen) ToggleFullscreen(); else Close(); break;
            case Key.Left: Show(_index - 1); break;
            case Key.Right: Show(_index + 1); break;
            case Key.F11: case Key.F: ToggleFullscreen(); break;
            case Key.Delete: OnDelete(this, new RoutedEventArgs()); break;
            case Key.D0: case Key.NumPad0: ResetZoom(); break;
        }
    }

    private void OnWheel(object sender, MouseWheelEventArgs e)
    {
        // Точка изображения p (в локальных координатах) должна остаться под курсором: s'·p + t' = s·p + t
        var p = e.GetPosition(Img);
        double s = Scale.ScaleX;
        double ns = Math.Clamp(s * (e.Delta > 0 ? 1.2 : 1 / 1.2), 1, 8);
        Pan.X += (s - ns) * p.X;
        Pan.Y += (s - ns) * p.Y;
        Scale.ScaleX = Scale.ScaleY = ns;
        if (ns <= 1.001) ResetZoom();
    }

    private void OnDown(object sender, MouseButtonEventArgs e)
    {
        if (e.ClickCount == 2) { ResetZoom(); return; }
        if (Scale.ScaleX <= 1) return;
        _dragStart = e.GetPosition(Stage);
        _panStart = new Point(Pan.X, Pan.Y);
        Stage.CaptureMouse();
    }

    private void OnMove(object sender, MouseEventArgs e)
    {
        if (_dragStart == null) return;
        var p = e.GetPosition(Stage);
        Pan.X = _panStart.X + (p.X - _dragStart.Value.X);
        Pan.Y = _panStart.Y + (p.Y - _dragStart.Value.Y);
    }

    private void OnUp(object sender, MouseButtonEventArgs e)
    {
        _dragStart = null;
        Stage.ReleaseMouseCapture();
    }

    private void OnDragWindow(object sender, MouseButtonEventArgs e)
    {
        if (e.ClickCount == 2) { ToggleFullscreen(); return; }
        if (!_fullscreen) try { DragMove(); } catch { }
    }

    private void ToggleFullscreen()
    {
        if (!_fullscreen)
        {
            _prevState = WindowState;
            WindowState = WindowState.Normal;
            WindowState = WindowState.Maximized;
            Topmost = true;
            _fullscreen = true;
        }
        else
        {
            Topmost = false;
            WindowState = _prevState;
            _fullscreen = false;
        }
    }

    private void OnFullscreen(object sender, RoutedEventArgs e) => ToggleFullscreen();
    private void OnPrev(object sender, RoutedEventArgs e) => Show(_index - 1);
    private void OnNext(object sender, RoutedEventArgs e) => Show(_index + 1);
    private void OnCloseClick(object sender, RoutedEventArgs e) => Close();

    private void OnCopy(object sender, RoutedEventArgs e)
    {
        var b = ImageLoader.LoadSync(_items[_index].Path, 0);
        if (b != null) { Clipboard.SetImage(b); AppServices.Toasts.Show("Скопировано в буфер обмена", null, ToastKind.Success, seconds: 2); }
    }

    private void OnFolder(object sender, RoutedEventArgs e) => Shell.ShowInExplorer(_items[_index].Path);

    private void OnDelete(object sender, RoutedEventArgs e)
    {
        if (_items.Count == 0) return;
        if (!Dialogs.Dialogs.Confirm("Удалить скриншот", "Файл скриншота будет удалён без возможности восстановления.", "Удалить", danger: true)) return;
        var it = _items[_index];
        Img.Source = null;
        AppServices.Screenshots.Delete(it.Shot);
        _items.RemoveAt(_index);
        if (_items.Count == 0) { Close(); return; }
        Show(Math.Min(_index, _items.Count - 1));
    }
}
