using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Animation;
using Fluo.App.Services;
using Fluo.App.ViewModels;

namespace Fluo.App.Views;

/// <summary>
/// Страница настроек: слева навигация по разделам, справа одна длинная прокручиваемая страница.
/// Клик по разделу плавно прокручивает к нему; при прокрутке подсвечивается текущий раздел.
/// Разделы находятся по Tag="sec:ключ" в визуальном дереве.
/// </summary>
public partial class SettingsView : UserControl
{
    private readonly Dictionary<string, FrameworkElement> _sections = new();
    private bool _navigating;

    private bool _active;

    public SettingsView()
    {
        InitializeComponent();
        Loaded += (_, _) => Activate();
        Unloaded += (_, _) => Deactivate();
        IsVisibleChanged += (_, e) =>
        {
            if (!IsLoaded) return;
            if (e.NewValue is true) Activate(); else Deactivate();
        };
    }

    private SettingsViewModel? Vm => DataContext as SettingsViewModel;
    private void OnMotionPreferenceChanged() => Vm?.RefreshMotionPreference();
    private void OnPendingScrollRequested()
    {
        var pending = SettingsViewModel.PendingSection;
        SettingsViewModel.PendingSection = null;
        if (pending != null) ScrollTo(pending, animate: true);
    }

    private void Activate()
    {
        if (_active) return;
        _active = true;
        Motion.Disabled += StopAnimation;
        Motion.SystemPreferenceChanged += OnMotionPreferenceChanged;
        if (Vm is { } vm)
        {
            vm.PendingScrollRequested -= OnPendingScrollRequested;
            vm.PendingScrollRequested += OnPendingScrollRequested;
            vm.OnShown();
        }
        if (_sections.Count == 0) Collect(Body);
        var pending = SettingsViewModel.PendingSection;
        SettingsViewModel.PendingSection = null;
        Dispatcher.BeginInvoke(() =>
        {
            UpdateSpacer();
            if (pending != null) ScrollTo(pending, animate: false);
            else UpdateActive();
        }, System.Windows.Threading.DispatcherPriority.Loaded);
    }

    private void Deactivate()
    {
        if (!_active) return;
        _active = false;
        Motion.Disabled -= StopAnimation;
        Motion.SystemPreferenceChanged -= OnMotionPreferenceChanged;
        if (Vm is { } vm) vm.PendingScrollRequested -= OnPendingScrollRequested;
        StopAnimation();
        SettingsViewModel.FlushSave();
        Vm?.OnHidden();
    }

    /// <summary>Отступ в конце страницы, чтобы последний раздел можно было прокрутить к верхнему краю.</summary>
    private void UpdateSpacer()
    {
        var last = Vm?.Sections.LastOrDefault();
        double lastH = last != null && _sections.TryGetValue(last.Key, out var el) ? el.ActualHeight : 0;
        Spacer.Height = Math.Max(40, Scroll.ViewportHeight - lastH - 30);
    }

    private void Collect(DependencyObject root)
    {
        int n = VisualTreeHelper.GetChildrenCount(root);
        for (int i = 0; i < n; i++)
        {
            var child = VisualTreeHelper.GetChild(root, i);
            if (child is FrameworkElement { Tag: string t } fe && t.StartsWith("sec:"))
                _sections[t[4..]] = fe;
            Collect(child);
        }
    }

    private double OffsetOf(FrameworkElement el)
    {
        try { return el.TransformToAncestor(Body).Transform(new Point(0, 0)).Y + Body.Margin.Top; }
        catch { return 0; }
    }

    private void OnNavClick(object sender, RoutedEventArgs e)
    {
        if (sender is FrameworkElement { Tag: string key }) ScrollTo(key, animate: true);
    }

    // ---------- Плавная прокрутка ----------
    private static readonly DependencyProperty AnimatedOffsetProperty = DependencyProperty.Register("AnimatedOffset", typeof(double), typeof(SettingsView),
        new PropertyMetadata(0.0, (d, e) =>
        {
            // Применяем только кадры идущей анимации (при снятии анимации значение откатывается к 0 — его игнорируем)
            var v = (SettingsView)d;
            if (v._navigating) v.Scroll.ScrollToVerticalOffset((double)e.NewValue);
        }));

    private void StopAnimation()
    {
        _navigating = false;
        BeginAnimation(AnimatedOffsetProperty, null);
    }

    private void ScrollTo(string key, bool animate)
    {
        if (!_sections.TryGetValue(key, out var el)) return;
        SetActive(key);
        double target = Math.Clamp(OffsetOf(el) - 6, 0, Scroll.ScrollableHeight);
        if (!Motion.Enabled || !animate || Math.Abs(target - Scroll.VerticalOffset) < 2)
        {
            StopAnimation();
            Scroll.ScrollToVerticalOffset(target);
            return;
        }
        _navigating = true;
        var a = new DoubleAnimation(Scroll.VerticalOffset, target, TimeSpan.FromMilliseconds(220))
        {
            EasingFunction = new CubicEase { EasingMode = EasingMode.EaseOut },
        };
        a.Completed += (_, _) => { if (_navigating) StopAnimation(); };
        BeginAnimation(AnimatedOffsetProperty, a, HandoffBehavior.SnapshotAndReplace);
    }

    private void OnScrollChanged(object sender, ScrollChangedEventArgs e)
    {
        if (e.ViewportHeightChange != 0) UpdateSpacer();
        if (_navigating) return;
        // Пользователь прокручивает колесом во время анимации — отдаём управление ему
        UpdateActive();
    }

    private void UpdateActive()
    {
        if (Vm == null || _sections.Count == 0) return;
        double y = Scroll.VerticalOffset + Math.Max(90, Scroll.ViewportHeight * 0.35);
        string? current = null;
        foreach (var s in Vm.Sections)
        {
            if (!_sections.TryGetValue(s.Key, out var el)) continue;
            if (OffsetOf(el) <= y) current = s.Key;
        }
        SetActive(current ?? Vm.Sections[0].Key);
    }

    private void SetActive(string key)
    {
        if (Vm == null) return;
        foreach (var s in Vm.Sections) s.IsActive = s.Key == key;
    }

    protected override void OnPreviewMouseWheel(System.Windows.Input.MouseWheelEventArgs e)
    {
        if (_navigating) StopAnimation();
        base.OnPreviewMouseWheel(e);
    }
}
