using System.Windows;
using System.Windows.Controls;

namespace Fluo.App.Controls;

/// <summary>
/// Адаптивная сетка: число колонок = сколько помещается колонок шириной не меньше MinColumnWidth (не больше MaxColumns).
/// Высота строки — по самому высокому элементу строки. Attached-свойство FullRow растягивает элемент на всю ширину.
/// </summary>
public sealed class AdaptiveGrid : Panel
{
    public static readonly DependencyProperty MinColumnWidthProperty = DependencyProperty.Register(nameof(MinColumnWidth), typeof(double), typeof(AdaptiveGrid),
        new FrameworkPropertyMetadata(320.0, FrameworkPropertyMetadataOptions.AffectsMeasure));
    public double MinColumnWidth { get => (double)GetValue(MinColumnWidthProperty); set => SetValue(MinColumnWidthProperty, value); }

    public static readonly DependencyProperty MaxColumnsProperty = DependencyProperty.Register(nameof(MaxColumns), typeof(int), typeof(AdaptiveGrid),
        new FrameworkPropertyMetadata(2, FrameworkPropertyMetadataOptions.AffectsMeasure));
    public int MaxColumns { get => (int)GetValue(MaxColumnsProperty); set => SetValue(MaxColumnsProperty, value); }

    public static readonly DependencyProperty SpacingProperty = DependencyProperty.Register(nameof(Spacing), typeof(double), typeof(AdaptiveGrid),
        new FrameworkPropertyMetadata(16.0, FrameworkPropertyMetadataOptions.AffectsMeasure));
    public double Spacing { get => (double)GetValue(SpacingProperty); set => SetValue(SpacingProperty, value); }

    public static readonly DependencyProperty FullRowProperty = DependencyProperty.RegisterAttached("FullRow", typeof(bool), typeof(AdaptiveGrid),
        new FrameworkPropertyMetadata(false, FrameworkPropertyMetadataOptions.AffectsParentMeasure));
    public static bool GetFullRow(DependencyObject o) => (bool)o.GetValue(FullRowProperty);
    public static void SetFullRow(DependencyObject o, bool v) => o.SetValue(FullRowProperty, v);

    private int Columns(double width)
    {
        if (double.IsInfinity(width) || width <= 0) return 1;
        int n = (int)Math.Floor((width + Spacing) / (MinColumnWidth + Spacing));
        return Math.Clamp(n, 1, Math.Max(1, MaxColumns));
    }

    /// <summary>Раскладка: список строк, каждая — список (элемент, колонка, ширина в колонках).</summary>
    private List<List<(UIElement el, int col, int span)>> Layout(int cols)
    {
        var rows = new List<List<(UIElement, int, int)>>();
        List<(UIElement, int, int)>? cur = null;
        int c = 0;
        foreach (UIElement el in InternalChildren)
        {
            if (el.Visibility == Visibility.Collapsed) continue;
            bool full = GetFullRow(el);
            if (full || cur == null || c >= cols)
            {
                cur = new List<(UIElement, int, int)>();
                rows.Add(cur);
                c = 0;
            }
            if (full)
            {
                cur.Add((el, 0, cols));
                c = cols;
            }
            else
            {
                cur.Add((el, c, 1));
                c++;
            }
        }
        return rows;
    }

    protected override Size MeasureOverride(Size available)
    {
        int cols = Columns(available.Width);
        double width = double.IsInfinity(available.Width) ? MinColumnWidth * cols + Spacing * (cols - 1) : available.Width;
        double colW = (width - Spacing * (cols - 1)) / cols;
        double h = 0;
        var rows = Layout(cols);
        foreach (var row in rows)
        {
            double rh = 0;
            foreach (var (el, _, span) in row)
            {
                el.Measure(new Size(colW * span + Spacing * (span - 1), double.PositiveInfinity));
                rh = Math.Max(rh, el.DesiredSize.Height);
            }
            h += rh;
        }
        foreach (UIElement el in InternalChildren)
            if (el.Visibility == Visibility.Collapsed) el.Measure(new Size(0, 0));
        h += Spacing * Math.Max(0, rows.Count - 1);
        return new Size(width, h);
    }

    protected override Size ArrangeOverride(Size final)
    {
        int cols = Columns(final.Width);
        double colW = (final.Width - Spacing * (cols - 1)) / cols;
        double y = 0;
        foreach (var row in Layout(cols))
        {
            double rh = row.Max(x => x.el.DesiredSize.Height);
            foreach (var (el, col, span) in row)
                el.Arrange(new Rect(col * (colW + Spacing), y, colW * span + Spacing * (span - 1), rh));
            y += rh + Spacing;
        }
        return final;
    }
}
