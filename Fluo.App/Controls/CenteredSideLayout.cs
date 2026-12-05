using System.Windows;
using System.Windows.Controls;

namespace Fluo.App.Controls;

/// <summary>
/// Раскладка «основной столбец по центру + боковая панель справа».
/// Первый дочерний элемент — основной (ширина до MainMaxWidth), второй — боковая панель шириной SideWidth.
/// На широком экране основной столбец стоит по центру области, панель — сразу справа от него.
/// Если места не хватает, блок сдвигается влево, а основной столбец сужается.
/// </summary>
public sealed class CenteredSideLayout : Panel
{
    public static readonly DependencyProperty MainMaxWidthProperty = DependencyProperty.Register(nameof(MainMaxWidth), typeof(double), typeof(CenteredSideLayout),
        new FrameworkPropertyMetadata(860.0, FrameworkPropertyMetadataOptions.AffectsMeasure));
    public static readonly DependencyProperty SideWidthProperty = DependencyProperty.Register(nameof(SideWidth), typeof(double), typeof(CenteredSideLayout),
        new FrameworkPropertyMetadata(320.0, FrameworkPropertyMetadataOptions.AffectsMeasure));
    public static readonly DependencyProperty GapProperty = DependencyProperty.Register(nameof(Gap), typeof(double), typeof(CenteredSideLayout),
        new FrameworkPropertyMetadata(28.0, FrameworkPropertyMetadataOptions.AffectsMeasure));

    public double MainMaxWidth { get => (double)GetValue(MainMaxWidthProperty); set => SetValue(MainMaxWidthProperty, value); }
    public double SideWidth { get => (double)GetValue(SideWidthProperty); set => SetValue(SideWidthProperty, value); }
    public double Gap { get => (double)GetValue(GapProperty); set => SetValue(GapProperty, value); }

    private UIElement? Main => InternalChildren.Count > 0 ? InternalChildren[0] : null;
    private UIElement? Side => InternalChildren.Count > 1 ? InternalChildren[1] : null;

    private (double left, double mainW) Layout(double avail)
    {
        double side = Side != null ? SideWidth + Gap : 0;
        double mainW = Math.Max(200, Math.Min(MainMaxWidth, avail - side));
        double left = Math.Max(0, (avail - mainW) / 2);
        if (left + mainW + side > avail) left = Math.Max(0, avail - mainW - side);
        return (left, mainW);
    }

    protected override Size MeasureOverride(Size available)
    {
        double avail = double.IsInfinity(available.Width) ? MainMaxWidth + SideWidth + Gap : available.Width;
        var (_, mainW) = Layout(avail);
        double h = 0;
        if (Main != null) { Main.Measure(new Size(mainW, available.Height)); h = Main.DesiredSize.Height; }
        if (Side != null) { Side.Measure(new Size(SideWidth, available.Height)); h = Math.Max(h, Side.DesiredSize.Height); }
        return new Size(Math.Min(avail, mainW + (Side != null ? SideWidth + Gap : 0)), h);
    }

    protected override Size ArrangeOverride(Size final)
    {
        var (left, mainW) = Layout(final.Width);
        Main?.Arrange(new Rect(left, 0, mainW, Math.Max(final.Height, Main.DesiredSize.Height)));
        Side?.Arrange(new Rect(left + mainW + Gap, 0, SideWidth, Side.DesiredSize.Height));
        return final;
    }
}
