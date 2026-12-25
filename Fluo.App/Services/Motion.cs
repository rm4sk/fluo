using System.Windows;
using System.Windows.Controls.Primitives;
using System.Windows.Media;
using System.Windows.Media.Animation;

namespace Fluo.App.Services;

/// <summary>Переходы интерфейса. Базовое значение всегда соответствует конечному состоянию.</summary>
public static class Motion
{
    private const int Micro = 120, Short = 220;
    private static readonly Dictionary<(IAnimatable Target, DependencyProperty Property), AnimationClock> Active = new();
    private static readonly Dictionary<FrameworkElement, (bool Compact, bool Ready)> Pending = new();
    private static readonly HashSet<FrameworkElement> CachedHosts = new();
    private static readonly BitmapCache PageCache = CreatePageCache();
    public static bool Enabled { get; private set; }
    public static event Action? Disabled;
    internal static event Action? SystemPreferenceChanged;

    private static BitmapCache CreatePageCache()
    {
        var cache = new BitmapCache { SnapsToDevicePixels = true };
        cache.Freeze();
        return cache;
    }

    internal static void Initialize()
    {
        SystemParameters.StaticPropertyChanged -= SystemChanged;
        SystemParameters.StaticPropertyChanged += SystemChanged;
        Refresh();
    }

    private static void SystemChanged(object? sender, System.ComponentModel.PropertyChangedEventArgs e)
    {
        if (e.PropertyName != nameof(SystemParameters.ClientAreaAnimation)) return;
        Application.Current?.Dispatcher.InvokeAsync(() =>
        {
            if (AppServices.Settings.Current.AnimationsEnabled.HasValue) return;
            Refresh();
            SystemPreferenceChanged?.Invoke();
        });
    }

    internal static void Refresh()
    {
        Enabled = AppServices.Settings.Current.AnimationsEnabled ?? SystemParameters.ClientAreaAnimation;
        Application.Current.Resources["LauncherPopupAnimation"] = Enabled ? PopupAnimation.Fade : PopupAnimation.None;
        if (Enabled) return;
        CompositionTarget.Rendering -= StartTransitions;
        foreach (var host in Pending.Keys) ResetPage(host);
        Pending.Clear();
        foreach (var host in CachedHosts.ToArray()) ClearPageCache(host);
        foreach (var key in Active.Keys.ToArray())
        {
            Stop(key.Target, key.Property);
            if (key.Target is ScaleTransform scale) scale.ScaleX = scale.ScaleY = 1;
        }
        Disabled?.Invoke();
    }

    internal static void Stop(IAnimatable target, DependencyProperty property)
    {
        if (Active.Remove((target, property))) target.ApplyAnimationClock(property, null);
    }

    // Не накапливаем часы при быстрой смене состояния. При отключении сразу виден финальный кадр.
    private static void Tween(IAnimatable target, DependencyProperty property, double from, double to,
        int duration, EasingMode easing = EasingMode.EaseOut, Action? onCompleted = null)
    {
        Stop(target, property);
        if (!Enabled || Math.Abs(from - to) < .0001) { onCompleted?.Invoke(); return; }
        var clock = new DoubleAnimation(from, to, TimeSpan.FromMilliseconds(duration))
        {
            EasingFunction = new CubicEase { EasingMode = easing },
            FillBehavior = FillBehavior.Stop
        }.CreateClock();
        var key = (target, property);
        Active[key] = clock;
        clock.Completed += (_, _) =>
        {
            if (Active.TryGetValue(key, out var latest) && latest == clock)
            {
                Stop(target, property);
                onCompleted?.Invoke();
            }
        };
        target.ApplyAnimationClock(property, clock);
    }

    // Только содержимое страницы, без шапки и боковой панели.
    internal static void Enter(FrameworkElement host, bool compact = false)
    {
        if (!Enabled || !host.IsLoaded) return;
        // Сложная страница сначала создаёт шаблоны. Отсчёт начинается после её первого кадра.
        if (Pending.Count == 0) CompositionTarget.Rendering += StartTransitions;
        Pending[host] = (compact, false);
    }

    private static void StartTransitions(object? sender, EventArgs e)
    {
        foreach (var (host, state) in Pending.ToArray())
        {
            if (!host.IsVisible || !host.IsLoaded)
            {
                if (state.Ready) ResetPage(host);
                Pending.Remove(host);
                continue;
            }
            if (!state.Ready)
            {
                Stop(host, UIElement.OpacityProperty);
                if (host.RenderTransform is TranslateTransform previous)
                    Stop(previous, TranslateTransform.YProperty);
                host.RenderTransform = new TranslateTransform(0, state.Compact ? 4 : 8);
                host.Opacity = state.Compact ? .65 : .45;
                Pending[host] = (state.Compact, true);
                continue;
            }
            Pending.Remove(host);
            var move = (TranslateTransform)host.RenderTransform;
            double y = move.Y, opacity = host.Opacity;
            int duration = state.Compact ? 170 : Short;
            ResetPage(host);
            if (host.CacheMode == null)
            {
                host.CacheMode = PageCache;
                CachedHosts.Add(host);
            }
            Tween(move, TranslateTransform.YProperty, y, 0, duration);
            Tween(host, UIElement.OpacityProperty, opacity, 1, duration, onCompleted: () => ClearPageCache(host));
        }
        if (Pending.Count == 0) CompositionTarget.Rendering -= StartTransitions;
    }

    private static void ClearPageCache(FrameworkElement host)
    {
        if (CachedHosts.Remove(host) && ReferenceEquals(host.CacheMode, PageCache))
            host.CacheMode = null;
    }

    private static void ResetPage(FrameworkElement host)
    {
        host.Opacity = 1;
        if (host.RenderTransform is TranslateTransform { IsFrozen: false } move) move.Y = 0;
        ClearPageCache(host);
    }

    internal static void DrawChart(UIElement chart, DependencyProperty progress, bool empty)
    {
        if (empty) Stop(chart, progress);
        else Tween(chart, progress, 0, 1, 420);
    }

    public static readonly DependencyProperty ScaleProperty = DependencyProperty.RegisterAttached(
        "Scale", typeof(double), typeof(Motion), new PropertyMetadata(1d, ScaleChanged));
    public static double GetScale(DependencyObject d) => (double)d.GetValue(ScaleProperty);
    public static void SetScale(DependencyObject d, double value) => d.SetValue(ScaleProperty, value);

    private static void ScaleChanged(DependencyObject d, DependencyPropertyChangedEventArgs e)
    {
        if (d is not FrameworkElement el) return;
        var scale = el.RenderTransform as ScaleTransform;
        if (scale == null || scale.IsFrozen)
        {
            if (!Enabled) return;
            el.RenderTransformOrigin = new Point(.5, .5);
            el.RenderTransform = scale = new ScaleTransform();
        }
        double x = scale.ScaleX, y = scale.ScaleY;
        double target = Enabled ? (double)e.NewValue : 1;
        bool cover = Math.Max((double)e.OldValue, target) > 1;
        int ms = cover ? (target > 1 ? Short : 155) : Micro;
        scale.ScaleX = scale.ScaleY = target;
        if (!el.IsLoaded) return;
        Tween(scale, ScaleTransform.ScaleXProperty, x, target, ms);
        Tween(scale, ScaleTransform.ScaleYProperty, y, target, ms);
    }

    public static readonly DependencyProperty ShowShadeProperty = DependencyProperty.RegisterAttached(
        "ShowShade", typeof(bool), typeof(Motion), new PropertyMetadata(false, ShadeChanged));
    public static bool GetShowShade(DependencyObject d) => (bool)d.GetValue(ShowShadeProperty);
    public static void SetShowShade(DependencyObject d, bool value) => d.SetValue(ShowShadeProperty, value);

    private static void ShadeChanged(DependencyObject d, DependencyPropertyChangedEventArgs e)
    {
        var shade = (FrameworkElement)d;
        double from = shade.Opacity;
        bool visible = (bool)e.NewValue;
        double to = visible ? 1 : 0;
        shade.Opacity = to;
        if (shade.IsLoaded) Tween(shade, UIElement.OpacityProperty, from, to, visible ? Short : 150,
            visible ? EasingMode.EaseOut : EasingMode.EaseIn);
    }

    public static readonly DependencyProperty KnobOffsetProperty = DependencyProperty.RegisterAttached(
        "KnobOffset", typeof(double), typeof(Motion), new PropertyMetadata(0d, KnobChanged));
    public static double GetKnobOffset(DependencyObject d) => (double)d.GetValue(KnobOffsetProperty);
    public static void SetKnobOffset(DependencyObject d, double value) => d.SetValue(KnobOffsetProperty, value);

    private static void KnobChanged(DependencyObject d, DependencyPropertyChangedEventArgs e)
    {
        var knob = (FrameworkElement)d;
        var move = knob.RenderTransform as TranslateTransform;
        if (move == null || move.IsFrozen) knob.RenderTransform = move = new TranslateTransform();
        double from = move.X, to = (double)e.NewValue;
        move.X = to;
        if (knob.IsLoaded) Tween(move, TranslateTransform.XProperty, from, to, Micro, EasingMode.EaseInOut);
    }

    public static readonly DependencyProperty SelectedProperty = DependencyProperty.RegisterAttached(
        "Selected", typeof(bool), typeof(Motion), new PropertyMetadata(false, SelectedChanged));
    public static bool GetSelected(DependencyObject d) => (bool)d.GetValue(SelectedProperty);
    public static void SetSelected(DependencyObject d, bool value) => d.SetValue(SelectedProperty, value);

    private static void SelectedChanged(DependencyObject d, DependencyPropertyChangedEventArgs e)
    {
        var mark = (FrameworkElement)d;
        if (!Enabled || !mark.IsLoaded || !(bool)e.NewValue) return;
        var scale = new ScaleTransform();
        mark.RenderTransformOrigin = new Point(.5, .5);
        mark.RenderTransform = scale;
        Tween(scale, ScaleTransform.ScaleXProperty, .72, 1, Micro);
        Tween(scale, ScaleTransform.ScaleYProperty, .72, 1, Micro);
        Tween(mark, UIElement.OpacityProperty, .35, 1, Micro);
    }
}
