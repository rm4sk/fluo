using System.Windows;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Animation;
using Fluo.App.Services;

namespace Fluo.App.Controls;

/// <summary>
/// Лёгкая столбчатая диаграмма (горизонтальные или вертикальные столбцы), рисуется в OnRender.
/// Анимирует рост столбцов при смене данных, подсвечивает столбец под курсором и показывает подсказку.
/// При отсутствии данных (пусто или все значения нулевые) рисует заглушку «Нет данных».
/// </summary>
public sealed class BarChart : FrameworkElement
{
    // ---------- Данные ----------
    public static readonly DependencyProperty ItemsProperty = DependencyProperty.Register(nameof(Items), typeof(IReadOnlyList<ChartItem>), typeof(BarChart),
        new FrameworkPropertyMetadata(null, FrameworkPropertyMetadataOptions.AffectsMeasure | FrameworkPropertyMetadataOptions.AffectsRender,
            (d, _) => ((BarChart)d).OnItemsChanged()));

    public IReadOnlyList<ChartItem>? Items { get => (IReadOnlyList<ChartItem>?)GetValue(ItemsProperty); set => SetValue(ItemsProperty, value); }

    public static readonly DependencyProperty OrientationProperty = DependencyProperty.Register(nameof(Orientation), typeof(ChartOrientation), typeof(BarChart),
        new FrameworkPropertyMetadata(ChartOrientation.Horizontal, FrameworkPropertyMetadataOptions.AffectsMeasure | FrameworkPropertyMetadataOptions.AffectsRender));

    public ChartOrientation Orientation { get => (ChartOrientation)GetValue(OrientationProperty); set => SetValue(OrientationProperty, value); }

    // ---------- Внешний вид ----------
    public static readonly DependencyProperty BarBrushProperty = Reg<Brush?>(nameof(BarBrush), null);
    public Brush? BarBrush { get => (Brush?)GetValue(BarBrushProperty); set => SetValue(BarBrushProperty, value); }

    public static readonly DependencyProperty TrackBrushProperty = Reg<Brush?>(nameof(TrackBrush), null);
    public Brush? TrackBrush { get => (Brush?)GetValue(TrackBrushProperty); set => SetValue(TrackBrushProperty, value); }

    public static readonly DependencyProperty LabelBrushProperty = Reg<Brush?>(nameof(LabelBrush), null);
    public Brush? LabelBrush { get => (Brush?)GetValue(LabelBrushProperty); set => SetValue(LabelBrushProperty, value); }

    public static readonly DependencyProperty ValueBrushProperty = Reg<Brush?>(nameof(ValueBrush), null);
    public Brush? ValueBrush { get => (Brush?)GetValue(ValueBrushProperty); set => SetValue(ValueBrushProperty, value); }

    public static readonly DependencyProperty GridBrushProperty = Reg<Brush?>(nameof(GridBrush), null);
    public Brush? GridBrush { get => (Brush?)GetValue(GridBrushProperty); set => SetValue(GridBrushProperty, value); }

    public static readonly DependencyProperty HighlightBrushProperty = Reg<Brush?>(nameof(HighlightBrush), null);
    public Brush? HighlightBrush { get => (Brush?)GetValue(HighlightBrushProperty); set => SetValue(HighlightBrushProperty, value); }

    public static readonly DependencyProperty RowHeightProperty = DependencyProperty.Register(nameof(RowHeight), typeof(double), typeof(BarChart),
        new FrameworkPropertyMetadata(30.0, FrameworkPropertyMetadataOptions.AffectsMeasure | FrameworkPropertyMetadataOptions.AffectsRender));
    public double RowHeight { get => (double)GetValue(RowHeightProperty); set => SetValue(RowHeightProperty, value); }

    public static readonly DependencyProperty LabelWidthProperty = Reg(nameof(LabelWidth), 150.0);
    public double LabelWidth { get => (double)GetValue(LabelWidthProperty); set => SetValue(LabelWidthProperty, value); }

    public static readonly DependencyProperty BarThicknessProperty = Reg(nameof(BarThickness), 10.0);
    public double BarThickness { get => (double)GetValue(BarThicknessProperty); set => SetValue(BarThicknessProperty, value); }

    /// <summary>Формат подписей оси Y (вертикальный режим), например "0.#".</summary>
    public static readonly DependencyProperty AxisFormatProperty = Reg(nameof(AxisFormat), "0.#");
    public string AxisFormat { get => (string)GetValue(AxisFormatProperty); set => SetValue(AxisFormatProperty, value); }

    /// <summary>Только целые деления оси (для количеств).</summary>
    public static readonly DependencyProperty IntegerAxisProperty = Reg(nameof(IntegerAxis), false);
    public bool IntegerAxis { get => (bool)GetValue(IntegerAxisProperty); set => SetValue(IntegerAxisProperty, value); }

    /// <summary>Высота диаграммы в вертикальном режиме и заглушки «нет данных».</summary>
    public static readonly DependencyProperty ChartHeightProperty = DependencyProperty.Register(nameof(ChartHeight), typeof(double), typeof(BarChart),
        new FrameworkPropertyMetadata(220.0, FrameworkPropertyMetadataOptions.AffectsMeasure | FrameworkPropertyMetadataOptions.AffectsRender));
    public double ChartHeight { get => (double)GetValue(ChartHeightProperty); set => SetValue(ChartHeightProperty, value); }

    public static readonly DependencyProperty EmptyTextProperty = Reg(nameof(EmptyText), "Нет данных");
    public string EmptyText { get => (string)GetValue(EmptyTextProperty); set => SetValue(EmptyTextProperty, value); }

    public static readonly DependencyProperty EmptyHintProperty = Reg<string?>(nameof(EmptyHint), null);
    public string? EmptyHint { get => (string?)GetValue(EmptyHintProperty); set => SetValue(EmptyHintProperty, value); }

    /// <summary>Фаза анимации роста столбцов 0..1.</summary>
    public static readonly DependencyProperty ProgressProperty = Reg(nameof(Progress), 1.0);
    public double Progress { get => (double)GetValue(ProgressProperty); set => SetValue(ProgressProperty, value); }

    private static DependencyProperty Reg<T>(string name, T def) =>
        DependencyProperty.Register(name, typeof(T), typeof(BarChart), new FrameworkPropertyMetadata(def, FrameworkPropertyMetadataOptions.AffectsRender));

    private int _hover = -1;
    private readonly ChartTip _tip;
    private readonly List<Rect> _hit = new();

    public BarChart()
    {
        SetResourceReference(BarBrushProperty, "AccentBrush");
        SetResourceReference(TrackBrushProperty, "ChipBrush");
        SetResourceReference(LabelBrushProperty, "SubTextBrush");
        SetResourceReference(ValueBrushProperty, "TextBrush");
        SetResourceReference(GridBrushProperty, "LineBrush");
        SetResourceReference(HighlightBrushProperty, "TextBrush");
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
        var a = new DoubleAnimation(0, 1, TimeSpan.FromMilliseconds(Orientation == ChartOrientation.Vertical ? 650 : 550))
        {
            EasingFunction = new CubicEase { EasingMode = EasingMode.EaseOut },
        };
        BeginAnimation(ProgressProperty, a);
    }

    protected override Size MeasureOverride(Size available)
    {
        double w = double.IsInfinity(available.Width) ? 300 : available.Width;
        if (ChartDraw.IsEmpty(Items)) return new Size(w, Math.Min(ChartHeight, 150));
        if (Orientation == ChartOrientation.Vertical) return new Size(w, ChartHeight);
        return new Size(w, Items!.Count * RowHeight);
    }

    protected override void OnRender(DrawingContext dc)
    {
        var size = new Size(ActualWidth, ActualHeight);
        dc.DrawRectangle(Brushes.Transparent, null, new Rect(size)); // для попадания мыши по всей области
        _hit.Clear();
        if (ChartDraw.IsEmpty(Items))
        {
            ChartDraw.Empty(dc, this, size, EmptyText, EmptyHint);
            return;
        }
        if (Orientation == ChartOrientation.Horizontal) RenderHorizontal(dc, size);
        else RenderVertical(dc, size);
    }

    private void RenderHorizontal(DrawingContext dc, Size size)
    {
        var items = Items!;
        double max = items.Max(i => i.Value);
        var labelBrush = LabelBrush ?? Brushes.Gray;
        var valueBrush = ValueBrush ?? Brushes.White;
        var hiBrush = HighlightBrush ?? valueBrush;
        var track = TrackBrush;
        var bar = BarBrush ?? Brushes.SlateBlue;

        double valueCol = items.Select(i => ChartDraw.Text(this, i.ValueText, 12, valueBrush, FontWeights.SemiBold).Width).DefaultIfEmpty(0).Max() + 12;
        double labelW = Math.Min(LabelWidth, size.Width * 0.45);
        double barX = labelW;
        double barW = Math.Max(10, size.Width - labelW - valueCol);
        double t = BarThickness;
        double rh = RowHeight;

        for (int i = 0; i < items.Count; i++)
        {
            var it = items[i];
            bool hot = i == _hover;
            double y = i * rh;
            var row = new Rect(0, y, size.Width, rh);
            _hit.Add(row);
            if (hot)
            {
                var hb = ChartDraw.Res(this, "HoverBrush", Brushes.Transparent);
                dc.DrawRoundedRectangle(hb, null, new Rect(-6, y + 1, size.Width + 12, rh - 2), 6, 6);
            }

            var label = ChartDraw.Text(this, it.Label, 12.5, hot ? hiBrush : labelBrush, maxWidth: labelW - 12);
            dc.DrawText(label, new Point(0, y + (rh - label.Height) / 2));

            double by = y + (rh - t) / 2;
            if (track != null) dc.DrawRoundedRectangle(track, null, new Rect(barX, by, barW, t), t / 2, t / 2);
            if (it.Value > 0 && max > 0)
            {
                double w = Math.Max(t, barW * (it.Value / max) * Progress);
                dc.PushOpacity(hot ? 1 : 0.88);
                dc.DrawRoundedRectangle(bar, null, new Rect(barX, by, w, t), t / 2, t / 2);
                dc.Pop();
            }

            var vt = ChartDraw.Text(this, it.ValueText, 12, valueBrush, FontWeights.SemiBold);
            dc.PushOpacity(Math.Clamp(Progress * 1.4, 0, 1));
            dc.DrawText(vt, new Point(barX + barW + 10, y + (rh - vt.Height) / 2));
            dc.Pop();
        }
    }

    private void RenderVertical(DrawingContext dc, Size size)
    {
        var items = Items!;
        double max = items.Max(i => i.Value);
        var (niceMax, ticks) = NiceAxis(max, IntegerAxis);
        var labelBrush = LabelBrush ?? Brushes.Gray;
        var valueBrush = ValueBrush ?? Brushes.White;
        var mutedBrush = ChartDraw.Res(this, "MutedBrush", Brushes.Gray);
        var gridPen = new Pen(GridBrush ?? Brushes.Gray, 1) { DashStyle = new DashStyle(new double[] { 3, 4 }, 0) };
        gridPen.Freeze();
        var bar = BarBrush ?? Brushes.SlateBlue;

        var tickTexts = Enumerable.Range(0, ticks + 1)
            .Select(k => ChartDraw.Text(this, (niceMax * k / ticks).ToString(AxisFormat, Format.Ru), 11, mutedBrush)).ToList();
        double axisW = tickTexts.Max(x => x.Width) + 10;
        double top = 18, bottom = 24;
        double plotH = Math.Max(20, size.Height - top - bottom);
        double plotW = Math.Max(20, size.Width - axisW);

        // Сетка
        for (int k = 0; k <= ticks; k++)
        {
            double y = Math.Round(top + plotH - plotH * k / ticks) + 0.5;
            dc.DrawLine(gridPen, new Point(axisW, y), new Point(size.Width, y));
            var tt = tickTexts[k];
            dc.DrawText(tt, new Point(axisW - 8 - tt.Width, y - tt.Height / 2));
        }

        int n = items.Count;
        double slot = plotW / n;
        double bw = Math.Max(3, Math.Min(slot * 0.62, 46));
        double r = Math.Min(5, bw / 2);

        // Прореживание подписей оси X
        double maxLabelW = items.Max(i => ChartDraw.Text(this, i.Label, 11, labelBrush).Width) + 8;
        int every = Math.Max(1, (int)Math.Ceiling(maxLabelW / slot));
        bool showValues = items.All(i => ChartDraw.Text(this, i.ValueText, 10.5, valueBrush).Width + 2 <= slot);

        for (int i = 0; i < n; i++)
        {
            var it = items[i];
            bool hot = i == _hover;
            double cx = axisW + slot * i + slot / 2;
            _hit.Add(new Rect(axisW + slot * i, 0, slot, size.Height));
            if (hot)
            {
                var hb = ChartDraw.Res(this, "HoverBrush", Brushes.Transparent);
                dc.DrawRoundedRectangle(hb, null, new Rect(cx - slot / 2 + 1, top - 14, slot - 2, plotH + 14), 6, 6);
            }
            double h = niceMax > 0 ? plotH * (it.Value / niceMax) * Progress : 0;
            if (it.Value > 0) h = Math.Max(2, h);
            double y0 = top + plotH;
            if (h > 0)
            {
                var rect = new Rect(cx - bw / 2, y0 - h, bw, h);
                dc.PushOpacity(hot ? 1 : 0.88);
                dc.DrawRoundedRectangle(bar, null, rect, r, r);
                if (h > r) dc.DrawRectangle(bar, null, new Rect(rect.X, y0 - Math.Min(r, h), bw, Math.Min(r, h))); // прямые нижние углы
                dc.Pop();
            }
            if (it.Value > 0 && (showValues || hot))
            {
                var vt = ChartDraw.Text(this, it.ValueText, 10.5, valueBrush, FontWeights.SemiBold);
                dc.PushOpacity(Math.Clamp(Progress * 1.3, 0, 1));
                dc.DrawText(vt, new Point(cx - vt.Width / 2, y0 - h - vt.Height - 2));
                dc.Pop();
            }
            if (i % every == 0 || hot)
            {
                var lt = ChartDraw.Text(this, it.Label, 11, hot ? (HighlightBrush ?? labelBrush) : labelBrush, maxWidth: Math.Max(slot * every - 4, 20));
                dc.DrawText(lt, new Point(cx - lt.Width / 2, y0 + 6));
            }
        }
    }

    /// <summary>«Красивая» шкала: шаг 1/2/2.5/5 × 10^n, 3–5 делений, минимальный запас сверху.</summary>
    private static (double max, int ticks) NiceAxis(double v, bool integer)
    {
        if (v <= 0) return (1, 4);
        double bestMax = double.MaxValue; int bestTicks = 4;
        double baseExp = Math.Pow(10, Math.Floor(Math.Log10(v / 5)) - 1);
        for (int e = 0; e < 4; e++)
        {
            double exp = baseExp * Math.Pow(10, e);
            foreach (var m in new[] { 1, 2, 2.5, 5 })
            {
                double step = m * exp;
                if (integer && (step < 1 || step % 1 != 0)) continue;
                int n = (int)Math.Ceiling(v / step - 1e-9);
                if (n < 1 || n > 5) continue;
                n = Math.Max(n, integer ? Math.Min(3, (int)Math.Max(1, Math.Ceiling(v))) : 3);
                double top = n * step;
                if (top < bestMax - 1e-9) { bestMax = top; bestTicks = n; }
            }
        }
        return bestMax == double.MaxValue ? (v, 4) : (bestMax, bestTicks);
    }

    // ---------- Взаимодействие ----------
    protected override void OnMouseMove(MouseEventArgs e)
    {
        base.OnMouseMove(e);
        if (ChartDraw.IsEmpty(Items)) return;
        var p = e.GetPosition(this);
        int idx = _hit.FindIndex(r => r.Contains(p));
        if (idx != _hover)
        {
            _hover = idx;
            InvalidateVisual();
            if (idx >= 0 && idx < Items!.Count)
            {
                var it = Items[idx];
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
