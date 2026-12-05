using System.Globalization;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Documents;
using System.Windows.Media;

namespace Fluo.App.Controls;

/// <summary>Точка данных для диаграмм (BarChart / DonutChart).</summary>
/// <param name="Label">Подпись (категория).</param>
/// <param name="Value">Значение (≥ 0).</param>
/// <param name="ValueText">Отформатированное значение для отображения.</param>
/// <param name="ToolTip">Подсказка при наведении (по умолчанию «Label: ValueText»).</param>
/// <param name="BrushKey">Ключ ресурса кисти (для сегментов DonutChart / отдельных столбцов).</param>
public sealed record ChartItem(string Label, double Value, string ValueText, string? ToolTip = null, string? BrushKey = null);

public enum ChartOrientation { Horizontal, Vertical }

/// <summary>Общие помощники отрисовки для самописных диаграмм.</summary>
internal static class ChartDraw
{
    public static Typeface Typeface(FrameworkElement e, FontWeight? weight = null) =>
        new(TextElement.GetFontFamily(e), FontStyles.Normal, weight ?? FontWeights.Normal, FontStretches.Normal);

    public static FormattedText Text(FrameworkElement e, string text, double size, Brush brush, FontWeight? weight = null,
        double maxWidth = 0, FontFamily? family = null)
    {
        var tf = family != null ? new Typeface(family, FontStyles.Normal, weight ?? FontWeights.Normal, FontStretches.Normal) : Typeface(e, weight);
        var ft = new FormattedText(text, CultureInfo.CurrentUICulture, FlowDirection.LeftToRight, tf, size, brush,
            VisualTreeHelper.GetDpi(e).PixelsPerDip);
        if (maxWidth > 0)
        {
            ft.MaxTextWidth = Math.Max(1, maxWidth);
            ft.MaxLineCount = 1;
            ft.Trimming = TextTrimming.CharacterEllipsis;
        }
        return ft;
    }

    public static Brush Res(FrameworkElement e, string key, Brush fallback) =>
        e.TryFindResource(key) as Brush ?? fallback;

    public static bool IsEmpty(IReadOnlyList<ChartItem>? items) => items == null || items.Count == 0 || items.All(i => !(i.Value > 0));

    /// <summary>Аккуратная заглушка «Нет данных» по центру области.</summary>
    public static void Empty(DrawingContext dc, FrameworkElement e, Size size, string text, string? hint)
    {
        var muted = Res(e, "MutedBrush", Brushes.Gray);
        var sub = Res(e, "SubTextBrush", Brushes.Gray);
        var iconFont = e.TryFindResource("IconFont") as FontFamily ?? new FontFamily("Segoe MDL2 Assets");
        var icon = Text(e, "\uE9D2", 22, muted, family: iconFont);
        var main = Text(e, text, 13, sub, FontWeights.SemiBold);
        FormattedText? h = null;
        if (!string.IsNullOrWhiteSpace(hint))
        {
            h = Text(e, hint!, 11.5, muted);
            h.MaxTextWidth = Math.Max(40, Math.Min(size.Width - 20, 360));
            h.TextAlignment = TextAlignment.Center;
        }
        double total = icon.Height + 6 + main.Height + (h != null ? 4 + h.Height : 0);
        double y = Math.Max(0, (size.Height - total) / 2);
        dc.PushOpacity(0.7);
        dc.DrawText(icon, new Point((size.Width - icon.Width) / 2, y));
        dc.Pop();
        y += icon.Height + 6;
        dc.DrawText(main, new Point((size.Width - main.Width) / 2, y));
        y += main.Height + 4;
        if (h != null) dc.DrawText(h, new Point((size.Width - h.MaxTextWidth) / 2, y));
    }
}

/// <summary>Всплывающая подсказка, следующая за курсором (для диаграмм, рисуемых в OnRender).</summary>
internal sealed class ChartTip
{
    private readonly ToolTip _tip;
    private readonly FrameworkElement _owner;

    public ChartTip(FrameworkElement owner)
    {
        _owner = owner;
        _tip = new ToolTip
        {
            Placement = System.Windows.Controls.Primitives.PlacementMode.Relative,
            PlacementTarget = owner,
        };
        owner.Unloaded += (_, _) => Hide();
    }

    public void Show(string text, Point at)
    {
        _tip.Content = text;
        _tip.HorizontalOffset = at.X + 14;
        _tip.VerticalOffset = at.Y + 18;
        if (!_tip.IsOpen) _tip.IsOpen = true;
    }

    public void Move(Point at)
    {
        if (!_tip.IsOpen) return;
        _tip.HorizontalOffset = at.X + 14;
        _tip.VerticalOffset = at.Y + 18;
    }

    public void Hide()
    {
        if (_tip.IsOpen) _tip.IsOpen = false;
    }
}
