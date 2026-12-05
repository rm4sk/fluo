using System.Windows;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Animation;
using Fluo.App.Services;

namespace Fluo.App.Controls;

/// <summary>
/// Кольцевая диаграмма с легендой справа. Цвет сегмента — ресурс ChartItem.BrushKey (или палитра по умолчанию).
/// Сегменты с нулевым значением не рисуются, но остаются в легенде. Пустые данные → «Нет данных».
/// </summary>
public sealed class DonutChart : FrameworkElement
{
    public static readonly DependencyProperty ItemsProperty = DependencyProperty.Register(nameof(Items), typeof(IReadOnlyList<ChartItem>), typeof(DonutChart),
        new FrameworkPropertyMetadata(null, FrameworkPropertyMetadataOptions.AffectsMeasure | FrameworkPropertyMetadataOptions.AffectsRender,
            (d, _) => ((DonutChart)d).OnItemsChanged()));
    public IReadOnlyList<ChartItem>? Items { get => (IReadOnlyList<ChartItem>?)GetValue(ItemsProperty); set => SetValue(ItemsProperty, value); }

    public static readonly DependencyProperty CenterTextProperty = Reg<string?>(nameof(CenterText), null);
    public string? CenterText { get => (string?)GetValue(CenterTextProperty); set => SetValue(CenterTextProperty, value); }

    public static readonly DependencyProperty CenterCaptionProperty = Reg<string?>(nameof(CenterCaption), null);
    public string? CenterCaption { get => (string?)GetValue(CenterCaptionProperty); set => SetValue(CenterCaptionProperty, value); }

    public static readonly DependencyProperty RingThicknessProperty = Reg(nameof(RingThickness), 20.0);
    public double RingThickness { get => (double)GetValue(RingThicknessProperty); set => SetValue(RingThicknessProperty, value); }

    public static readonly DependencyProperty ChartHeightProperty = DependencyProperty.Register(nameof(ChartHeight), typeof(double), typeof(DonutChart),
        new FrameworkPropertyMetadata(200.0, FrameworkPropertyMetadataOptions.AffectsMeasure | FrameworkPropertyMetadataOptions.AffectsRender));
    public double ChartHeight { get => (double)GetValue(ChartHeightProperty); set => SetValue(ChartHeightProperty, value); }

    public static readonly DependencyProperty EmptyTextProperty = Reg(nameof(EmptyText), "Нет данных");
    public string EmptyText { get => (string)GetValue(EmptyTextProperty); set => SetValue(EmptyTextProperty, value); }

    public static readonly DependencyProperty EmptyHintProperty = Reg<string?>(nameof(EmptyHint), null);
    public string? EmptyHint { get => (string?)GetValue(EmptyHintProperty); set => SetValue(EmptyHintProperty, value); }

    public static readonly DependencyProperty ProgressProperty = Reg(nameof(Progress), 1.0);
    public double Progress { get => (double)GetValue(ProgressProperty); set => SetValue(ProgressProperty, value); }

    private static DependencyProperty Reg<T>(string name, T def) =>
        DependencyProperty.Register(name, typeof(T), typeof(DonutChart), new FrameworkPropertyMetadata(def, FrameworkPropertyMetadataOptions.AffectsRender));

    private static readonly string[] Palette = { "AccentBrush", "Accent2Brush", "WarningBrush", "DangerBrush", "MutedBrush", "StarBrush" };

    private int _hover = -1;
    private readonly ChartTip _tip;
    private readonly List<Rect> _legendHit = new();
    private Point _center;
    private double _rOuter, _rInner;

    public DonutChart()
    {
        SnapsToDevicePixels = true;
        _tip = new ChartTip(this);
        Loaded += (_, _) => { ThemeManager.ThemeChanged += OnTheme; Animate(); };
        Unloaded += (_, _) => ThemeManager.ThemeChanged -= OnTheme;
    }

    private void OnTheme() => InvalidateVisual();

    private void OnItemsChanged()
    {
        _hover = -1;
        _tip.Hide();
        if (IsLoaded) Animate();
    }

    private void Animate()
    {
        if (ChartDraw.IsEmpty(Items)) { BeginAnimation(ProgressProperty, null); Progress = 1; return; }
        BeginAnimation(ProgressProperty, new DoubleAnimation(0, 1, TimeSpan.FromMilliseconds(750)) { EasingFunction = new CubicEase { EasingMode = EasingMode.EaseOut } });
    }

    protected override Size MeasureOverride(Size available)
    {
        double w = double.IsInfinity(available.Width) ? 300 : available.Width;
        if (ChartDraw.IsEmpty(Items)) return new Size(w, Math.Min(ChartHeight, 150));
        double legendH = Items!.Count * 28 + 8;
        return new Size(w, Math.Max(ChartHeight, legendH));
    }

    private Brush BrushFor(int i, ChartItem it) =>
        ChartDraw.Res(this, it.BrushKey ?? Palette[i % Palette.Length], Brushes.SlateBlue);

    protected override void OnRender(DrawingContext dc)
    {
        var size = new Size(ActualWidth, ActualHeight);
        dc.DrawRectangle(Brushes.Transparent, null, new Rect(size));
        _legendHit.Clear();
        if (ChartDraw.IsEmpty(Items)) { ChartDraw.Empty(dc, this, size, EmptyText, EmptyHint); return; }

        var items = Items!;
        double total = items.Sum(i => Math.Max(0, i.Value));
        double d = Math.Min(size.Height - 8, Math.Min(ChartHeight, size.Width * 0.45));
        _rOuter = d / 2;
        double thick = Math.Min(RingThickness, _rOuter * 0.45);
        _rInner = _rOuter - thick;
        double rMid = _rOuter - thick / 2;
        _center = new Point(_rOuter + 4, size.Height / 2);

        // Подложка кольца
        var track = ChartDraw.Res(this, "ChipBrush", Brushes.DimGray);
        dc.DrawEllipse(null, new Pen(track, thick), _center, rMid, rMid);

        double start = -90;
        int positive = items.Count(i => i.Value > 0);
        double gap = positive > 1 ? 1.6 : 0;
        double sweepTotal = 360 * Progress;
        for (int i = 0; i < items.Count; i++)
        {
            var it = items[i];
            if (!(it.Value > 0)) continue;
            double sweep = it.Value / total * sweepTotal;
            bool hot = i == _hover;
            double s = Math.Max(0.01, sweep - gap);
            var pen = new Pen(BrushFor(i, it), hot ? thick + 6 : thick) { StartLineCap = PenLineCap.Flat, EndLineCap = PenLineCap.Flat };
            dc.PushOpacity(_hover < 0 || hot ? 1 : 0.55);
            DrawArc(dc, pen, _center, rMid, start + gap / 2, s);
            dc.Pop();
            start += sweep;
        }

        // Центр
        var textBrush = ChartDraw.Res(this, "TextBrush", Brushes.White);
        var muted = ChartDraw.Res(this, "MutedBrush", Brushes.Gray);
        var display = TryFindResource("DisplayFont") as FontFamily;
        string? ct = CenterText, cc = CenterCaption;
        if (_hover >= 0 && _hover < items.Count)
        {
            var h = items[_hover];
            ct = h.ValueText;
            cc = h.Label;
        }
        if (!string.IsNullOrEmpty(ct))
        {
            var t1 = ChartDraw.Text(this, ct!, Math.Max(14, Math.Min(24, _rInner * 0.42)), textBrush, FontWeights.SemiBold, family: display);
            var t2 = string.IsNullOrEmpty(cc) ? null : ChartDraw.Text(this, cc!, 11, muted, maxWidth: _rInner * 1.6);
            double th = t1.Height + (t2?.Height ?? 0);
            dc.DrawText(t1, new Point(_center.X - t1.Width / 2, _center.Y - th / 2));
            if (t2 != null) dc.DrawText(t2, new Point(_center.X - t2.Width / 2, _center.Y - th / 2 + t1.Height));
        }

        // Легенда
        double lx = _center.X + _rOuter + 28;
        double lw = Math.Max(60, size.Width - lx);
        double rowH = 28;
        double ly = Math.Max(0, (size.Height - items.Count * rowH) / 2);
        var sub = ChartDraw.Res(this, "SubTextBrush", Brushes.Gray);
        var hover = ChartDraw.Res(this, "HoverBrush", Brushes.Transparent);
        for (int i = 0; i < items.Count; i++)
        {
            var it = items[i];
            double y = ly + i * rowH;
            var row = new Rect(lx - 8, y, lw + 8, rowH);
            _legendHit.Add(row);
            if (i == _hover) dc.DrawRoundedRectangle(hover, null, row, 6, 6);
            dc.DrawRoundedRectangle(BrushFor(i, it), null, new Rect(lx, y + rowH / 2 - 5, 10, 10), 3, 3);
            string pct = total > 0 ? $"{it.Value / total * 100:0}%" : "";
            var vt = ChartDraw.Text(this, it.ValueText, 12.5, textBrush, FontWeights.SemiBold);
            var pt = ChartDraw.Text(this, pct, 11.5, muted);
            double rightW = vt.Width + 10 + 38;
            var lt = ChartDraw.Text(this, it.Label, 12.5, it.Value > 0 ? sub : muted, maxWidth: Math.Max(20, lw - 18 - rightW));
            dc.DrawText(lt, new Point(lx + 18, y + (rowH - lt.Height) / 2));
            double rx = lx + lw - 4;
            dc.DrawText(pt, new Point(rx - pt.Width, y + (rowH - pt.Height) / 2));
            dc.DrawText(vt, new Point(rx - 38 - vt.Width, y + (rowH - vt.Height) / 2));
        }
    }

    private static void DrawArc(DrawingContext dc, Pen pen, Point c, double r, double startDeg, double sweepDeg)
    {
        if (sweepDeg >= 359.99)
        {
            dc.DrawEllipse(null, pen, c, r, r);
            return;
        }
        double a0 = startDeg * Math.PI / 180, a1 = (startDeg + sweepDeg) * Math.PI / 180;
        var p0 = new Point(c.X + r * Math.Cos(a0), c.Y + r * Math.Sin(a0));
        var p1 = new Point(c.X + r * Math.Cos(a1), c.Y + r * Math.Sin(a1));
        var g = new StreamGeometry();
        using (var ctx = g.Open())
        {
            ctx.BeginFigure(p0, false, false);
            ctx.ArcTo(p1, new Size(r, r), 0, sweepDeg > 180, SweepDirection.Clockwise, true, false);
        }
        g.Freeze();
        dc.DrawGeometry(null, pen, g);
    }

    private int HitTestSegment(Point p)
    {
        var items = Items;
        if (items == null) return -1;
        int li = _legendHit.FindIndex(r => r.Contains(p));
        if (li >= 0) return li;
        double dx = p.X - _center.X, dy = p.Y - _center.Y;
        double dist = Math.Sqrt(dx * dx + dy * dy);
        if (dist < _rInner - 2 || dist > _rOuter + 4) return -1;
        double ang = Math.Atan2(dy, dx) * 180 / Math.PI + 90;
        if (ang < 0) ang += 360;
        double total = items.Sum(i => Math.Max(0, i.Value));
        if (total <= 0) return -1;
        double acc = 0;
        for (int i = 0; i < items.Count; i++)
        {
            if (!(items[i].Value > 0)) continue;
            acc += items[i].Value / total * 360;
            if (ang <= acc) return i;
        }
        return -1;
    }

    protected override void OnMouseMove(MouseEventArgs e)
    {
        base.OnMouseMove(e);
        if (ChartDraw.IsEmpty(Items)) return;
        var p = e.GetPosition(this);
        int idx = HitTestSegment(p);
        if (idx != _hover)
        {
            _hover = idx;
            InvalidateVisual();
            if (idx >= 0)
            {
                var it = Items![idx];
                _tip.Show(it.ToolTip ?? $"{it.Label}: {it.ValueText}", p);
            }
            else _tip.Hide();
        }
        else _tip.Move(p);
    }

    protected override void OnMouseLeave(MouseEventArgs e)
    {
        base.OnMouseLeave(e);
        _hover = -1;
        _tip.Hide();
        InvalidateVisual();
    }
}
