using System.Windows;
using System.Windows.Media;
using Fluo.App.Services;

namespace Fluo.App.Controls;

/// <summary>Миниатюра из цветов самой темы. Размеры в DIP, без растровых ресурсов.</summary>
public sealed class PalettePreview : FrameworkElement
{
    public static readonly DependencyProperty PaletteProperty = DependencyProperty.Register(
        nameof(Palette), typeof(ThemeDef), typeof(PalettePreview), new FrameworkPropertyMetadata(null, FrameworkPropertyMetadataOptions.AffectsRender));
    public ThemeDef? Palette { get => (ThemeDef?)GetValue(PaletteProperty); set => SetValue(PaletteProperty, value); }

    private static Color Parse(string s) => (Color)ColorConverter.ConvertFromString(s);
    private static Color Mix(Color a, Color b, double f) => Color.FromRgb(
        (byte)(a.R + (b.R - a.R) * f), (byte)(a.G + (b.G - a.G) * f), (byte)(a.B + (b.B - a.B) * f));
    private static SolidColorBrush Solid(Color c) { var b = new SolidColorBrush(c); b.Freeze(); return b; }

    // У каждой миниатюры те же три опорных цвета, что и у фона окна.
    private static void DrawGradient(DrawingContext dc, Rect box, ThemeDef t, ThemeGradient gradient)
    {
        Color start = Parse(t.Sidebar), center = Parse(gradient.Middle), end = Parse(gradient.End);
        Color accent = Parse(t.Accent), play = Parse(t.Accent2), paper = Parse(t.Bg);
        var backdrop = new LinearGradientBrush { StartPoint = new Point(.12, 0), EndPoint = new Point(.85, 1) };
        backdrop.GradientStops.Add(new GradientStop(start, 0));
        backdrop.GradientStops.Add(new GradientStop(center, .5));
        backdrop.GradientStops.Add(new GradientStop(end, 1));
        backdrop.Freeze();
        dc.PushClip(new RectangleGeometry(box, 8, 8));
        dc.DrawRectangle(backdrop, null, box);
        var scale = Math.Min(box.Height / 88, (box.Width - 56) / 120);
        dc.PushTransform(new TranslateTransform(box.Width, (box.Height - 88 * scale) / 2));
        dc.PushTransform(new ScaleTransform(scale, scale));
        var hot = Mix(end, accent, t.IsDark ? .96 : .63);
        var cool = Mix(start, play, t.IsDark ? .92 : .58);
        var glow = new RadialGradientBrush(hot, Color.FromArgb(0, hot.R, hot.G, hot.B));
        glow.Freeze();
        dc.PushOpacity(.45);
        dc.DrawEllipse(glow, null, new Point(-45, 50), 71, 66);
        dc.Pop();
        Brush Ramp(Color a, Color b, double angle = 60) { var g = new LinearGradientBrush(a, b, angle); g.Freeze(); return g; }
        void Layer(string data, Brush fill, double opacity = 1)
        {
            dc.PushOpacity(opacity);
            dc.DrawGeometry(fill, null, Geometry.Parse(data));
            dc.Pop();
        }
        void Star(double x, double y, double radius)
        {
            dc.PushTransform(new TranslateTransform(x, y));
            dc.PushTransform(new ScaleTransform(radius, radius));
            Layer("M-1,0 Q0,-.08 0,-1 Q.1,-.05 1,0 Q.1,.08 0,1 Q-.1,.08 -1,0 Z", Solid(Parse(t.Text)));
            dc.Pop(); dc.Pop();
        }
        switch (gradient.Motif)
        {
            case Motif.Aurora:
                Layer("M-124,-8 Q-83,99 -55,23 T10,-8 L14,0 Q-16,-9 -53,48 T-124,-8", Ramp(start, cool, 85));
                Layer("M-150,37 Q-70,92 -23,34 Q-4,9 10,15 L10,44 Q-62,93 -150,37 Z", Ramp(hot, end, 100));
                Layer("M-120,82 Q-53,20 10,61 L10,92 H-120 Z", Ramp(hot, center, 72), .62);
                Layer("M-107,92 Q-34,20 14,79 L14,98 H-107 Z", Ramp(end, paper));
                Star(-38, 17, 5); Star(-89, 44, 2.7); Star(-26, 65, 3);
                break;
            case Motif.Tide:
                Layer("M-240,30 C-65,100 -55,-8 4,21 L4,96 H-240Z", Ramp(cool, center, 71));
                Layer("M-240,31 C-66,117 -54,2 6,35 L6,98 H-240Z", Ramp(hot, end, 80));
                Layer("M-240,38 C-63,128 -48,12 6,41 V101 H-240 Z", Ramp(center, hot, 30));
                Layer("M-160,93 Q-81,28 4,79 V99 H-160 Z", Ramp(end, paper, 15), .79);
                break;
        }
        dc.Pop(); dc.Pop();
        var fade = new LinearGradientBrush { StartPoint = new Point(0, .5), EndPoint = new Point(1, .5) };
        fade.GradientStops.Add(new GradientStop(start, 0));
        fade.GradientStops.Add(new GradientStop(Color.FromArgb(247, start.R, start.G, start.B), Math.Min(.53, 87 / box.Width)));
        fade.GradientStops.Add(new GradientStop(Color.FromArgb(0, start.R, start.G, start.B), .75));
        fade.Freeze();
        dc.DrawRectangle(fade, null, box);
        dc.Pop();
    }

    protected override void OnRender(DrawingContext dc)
    {
        if (Palette is not { } t || ActualHeight < 10 || ActualWidth < 10) return;
        var w = ActualWidth;
        var h = ActualHeight;
        var bounds = new Rect(0, 0, w, h);
        if (t.Gradient is { } gradient) { DrawGradient(dc, bounds, t, gradient); return; }
        var ground = Parse(t.Bg);
        var baseColor = Parse(t.Panel);
        var ink = Parse(t.Text);
        var first = Parse(t.Accent);
        var second = Parse(t.Accent2);
        var night = t.IsDark;
        var mist = Mix(baseColor, first, night ? .42 : .22);
        var shape = t.Id switch
        {
            "Midnight" or "Light" or "Amoled" => 0,
            "Forest" or "Sage" => 1,
            "Iris" or "Lagoon" or "Dark" => 2,
            _ => 3
        };
        bool moon = t.Id is "Midnight" or "Amoled" or "Iris";
        var sky = new LinearGradientBrush(ground, mist, new Point(.12, .5), new Point(1, .6));
        sky.Freeze();
        dc.PushClip(new RectangleGeometry(bounds, 8, 8));
        dc.DrawRectangle(sky, null, bounds);
        // Линии горизонта сохраняют пропорции при смене числа колонок.
        double scale = h / 88;
        dc.PushTransform(new TranslateTransform(w, 0));
        dc.PushTransform(new ScaleTransform(scale, scale));
        void Cut(string path, Color c) => dc.DrawGeometry(Solid(c), null, Geometry.Parse(path));
        void Speck(double x, double y, double r, Color c)
            => dc.DrawEllipse(Solid(c), null, new Point(x, y), r, r);
        var sunX = shape switch { 0 => -68, 1 => -60, 2 => -58, _ => -54 };
        var sunY = shape == 3 ? 39 : 30;
        var sun = Mix(night ? second : first, night ? ink : baseColor, night ? .15 : .3);
        if (t.Id == "Sepia") sun = Mix(first, Parse(t.Star), .48);
        var halo = new RadialGradientBrush(Color.FromArgb(86, sun.R, sun.G, sun.B), Color.FromArgb(0, sun.R, sun.G, sun.B));
        halo.Freeze();
        dc.DrawEllipse(halo, null, new Point(sunX, sunY), 38, 38);
        if (moon)
        {
            var disc = new EllipseGeometry(new Point(sunX, sunY), 12, 12);
            var shade = new EllipseGeometry(new Point(sunX + 5.5, sunY - 4.5), 11, 11);
            dc.DrawGeometry(Solid(sun), null, new CombinedGeometry(GeometryCombineMode.Exclude, disc, shade));
        }
        else Speck(sunX, sunY, shape == 3 ? 18 : 11, sun);
        if (night && shape != 3)
        {
            foreach (var (x, y) in new[] { (-35, 23), (-96, 29), (-80, 10), (-46, 38), (-107, 12), (-16, 37), (-62, 51) })
                Speck(x, y, .8, Mix(ink, first, .36));
            Cut("M-43,9 L-42,12 -39,13 -42,14 -43,17 -44,14 -47,13 -44,12 Z", ink);
        }
        Color high = Mix(baseColor, first, night ? .79 : .45);
        Color mid = Mix(baseColor, first, night ? .45 : .68);
        Color low = Mix(ground, second, night ? .31 : .78);
        if (shape == 0)
        {
            Cut("M-163,82 L-108,42 -91,54 -82,51 -69,58 -40,32 -18,51 0,42 V88 H-163 Z", high);
            Cut("M-64,55 L-40,32 -45,45 -41,44 -53,61 Z", Mix(high, ink, .38));
            Cut("M-169,88 L-97,61 -78,68 -38,49 -18,56 0,49 V88 Z", mid);
            Cut("M-172,88 L-101,73 -85,78 -34,65 0,59 V88 Z", low);
        }
        else if (shape == 1)
        {
            Cut("M-158,72 Q-115,24 -77,50 Q-56,60 -37,45 L0,30 V88 H-158 Z", high);
            Cut("M-174,78 Q-125,44 -92,58 Q-51,68 0,38 V88 H-174 Z", mid);
            for (int i = 0; i < 18; i++)
            {
                double x = -2 - i * 5.4, y = 49 + i * 1.83;
                dc.PushTransform(new TranslateTransform(x, y));
                var k = .35 + ((i * 71) % 11) * .064;
                dc.PushTransform(new ScaleTransform(k, k));
                Cut("M0,-24 L-4,-12 -2,-13 -6,-6 -3,-7 -9,2 9,2 3,-7 6,-6 2,-13 4,-12 Z", low);
                dc.Pop(); dc.Pop();
            }
            Cut("M-155,88 L-90,77 -14,51 0,46 V88 Z", low);
        }
        else if (shape == 2)
        {
            Cut("M-184,57 C-119,3 -64,99 0,31 V88 H-184 Z", high);
            Cut("M-182,67 C-109,22 -67,105 0,39 V88 H-182 Z", mid);
            Cut("M-150,80 C-91,38 -56,112 0,52 V88 H-150 Z", low);
            Cut("M-118,88 Q-32,89 0,70 V88 Z", Mix(low, ground, .4));
        }
        else
        {
            Cut("M-190,53 Q-136,22 -85,49 T0,33 V88 H-190 Z", high);
            Cut("M-155,72 Q-123,48 -78,59 T0,46 V88 H-155 Z", mid);
            Cut("M-160,88 Q-93,61 -59,71 Q-33,79 0,55 V88 Z", low);
        }
        dc.Pop(); dc.Pop();
        // Непрозрачная подложка под названием сохраняет читаемость на узких карточках.
        var fade = new LinearGradientBrush { StartPoint = new Point(0, .5), EndPoint = new Point(1, .5) };
        fade.GradientStops.Add(new GradientStop(ground, 0));
        fade.GradientStops.Add(new GradientStop(ground, Math.Min(.5, 74 / w)));
        fade.GradientStops.Add(new GradientStop(Color.FromArgb(0, ground.R, ground.G, ground.B), .79));
        fade.Freeze();
        dc.DrawRectangle(fade, null, bounds);
        dc.Pop();
    }
}
