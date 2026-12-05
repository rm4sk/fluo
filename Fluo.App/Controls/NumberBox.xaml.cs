using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;

namespace Fluo.App.Controls;

/// <summary>
/// Поле ввода целого числа с кнопками ▲/▼, колесом мыши и клавишами ↑/↓. Значение ограничено Minimum..Maximum.
/// Привязка: Value="{Binding Some}" (двусторонняя по умолчанию). Suffix — единица измерения справа («мин», «дн.»).
/// </summary>
public partial class NumberBox : UserControl
{
    public static readonly DependencyProperty ValueProperty = DependencyProperty.Register(nameof(Value), typeof(int), typeof(NumberBox),
        new FrameworkPropertyMetadata(0, FrameworkPropertyMetadataOptions.BindsTwoWayByDefault, (d, _) => ((NumberBox)d).UpdateText(), (d, v) => ((NumberBox)d).Clamp((int)v)));
    public int Value { get => (int)GetValue(ValueProperty); set => SetValue(ValueProperty, value); }

    public static readonly DependencyProperty MinimumProperty = DependencyProperty.Register(nameof(Minimum), typeof(int), typeof(NumberBox),
        new PropertyMetadata(0, (d, _) => d.CoerceValue(ValueProperty)));
    public int Minimum { get => (int)GetValue(MinimumProperty); set => SetValue(MinimumProperty, value); }

    public static readonly DependencyProperty MaximumProperty = DependencyProperty.Register(nameof(Maximum), typeof(int), typeof(NumberBox),
        new PropertyMetadata(int.MaxValue, (d, _) => d.CoerceValue(ValueProperty)));
    public int Maximum { get => (int)GetValue(MaximumProperty); set => SetValue(MaximumProperty, value); }

    public static readonly DependencyProperty StepProperty = DependencyProperty.Register(nameof(Step), typeof(int), typeof(NumberBox), new PropertyMetadata(1));
    public int Step { get => (int)GetValue(StepProperty); set => SetValue(StepProperty, value); }

    public static readonly DependencyProperty SuffixProperty = DependencyProperty.Register(nameof(Suffix), typeof(string), typeof(NumberBox),
        new PropertyMetadata(null, (d, e) => ((NumberBox)d).SuffixText.Text = e.NewValue as string ?? ""));
    public string? Suffix { get => (string?)GetValue(SuffixProperty); set => SetValue(SuffixProperty, value); }

    public NumberBox()
    {
        InitializeComponent();
        UpdateText();
        IsKeyboardFocusWithinChanged += (_, _) =>
            Bd.SetResourceReference(Border.BorderBrushProperty, IsKeyboardFocusWithin ? "AccentBrush" : "LineBrush");
        MouseEnter += (_, _) => { if (!IsKeyboardFocusWithin) Bd.SetResourceReference(Border.BorderBrushProperty, "MutedBrush"); };
        MouseLeave += (_, _) => { if (!IsKeyboardFocusWithin) Bd.SetResourceReference(Border.BorderBrushProperty, "LineBrush"); };
        IsEnabledChanged += (_, _) => Opacity = IsEnabled ? 1 : 0.5;
    }

    private object Clamp(int v) => Math.Clamp(v, Minimum, Math.Max(Minimum, Maximum));

    private void UpdateText()
    {
        var t = Value.ToString();
        if (Box.Text != t) Box.Text = t;
    }

    private void Commit()
    {
        if (int.TryParse(Box.Text.Trim(), out var v)) Value = v;
        UpdateText();
    }

    private void Add(int delta)
    {
        Commit();
        long nv = (long)Value + delta;
        Value = (int)Math.Clamp(nv, int.MinValue, int.MaxValue);
        UpdateText();
    }

    private void OnPreviewText(object sender, TextCompositionEventArgs e)
    {
        foreach (var ch in e.Text)
            if (!char.IsDigit(ch) && !(ch == '-' && Minimum < 0)) { e.Handled = true; return; }
    }

    private void OnLostFocus(object sender, KeyboardFocusChangedEventArgs e) => Commit();

    private void OnKey(object sender, KeyEventArgs e)
    {
        switch (e.Key)
        {
            case Key.Enter: Commit(); Box.SelectAll(); e.Handled = true; break;
            case Key.Up: Add(Step); e.Handled = true; break;
            case Key.Down: Add(-Step); e.Handled = true; break;
            case Key.Escape: UpdateText(); Keyboard.ClearFocus(); e.Handled = true; break;
        }
    }

    protected override void OnMouseWheel(MouseWheelEventArgs e)
    {
        // Колесо меняет значение только когда поле в фокусе — иначе прокрутка страницы не должна случайно менять настройки
        if (!IsKeyboardFocusWithin) { base.OnMouseWheel(e); return; }
        Add(e.Delta > 0 ? Step : -Step);
        e.Handled = true;
    }

    private void OnUp(object sender, RoutedEventArgs e) => Add(Step);
    private void OnDown(object sender, RoutedEventArgs e) => Add(-Step);
}
