using System.Globalization;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using Fluo.Core.Models;

namespace Fluo.App.Controls;

/// <summary>
/// Пользовательская оценка 1.0–10.0 с шагом 0.1: ряд цифр 1–10 (щелчок — целая оценка) и поле для ввода с клавиатуры
/// (например «7.5» или «7,5»; Enter — сохранить, Esc — отменить, ↑/↓ и колесо мыши — ±0.1, с Shift — ±1).
/// </summary>
public sealed class RatingBar : StackPanel
{
    public static readonly DependencyProperty ValueProperty = DependencyProperty.Register(nameof(Value), typeof(double?), typeof(RatingBar),
        new FrameworkPropertyMetadata(null, FrameworkPropertyMetadataOptions.BindsTwoWayByDefault, (d, _) => ((RatingBar)d).Sync()));

    public double? Value
    {
        get => (double?)GetValue(ValueProperty);
        set => SetValue(ValueProperty, value);
    }

    private readonly List<Border> _cells = new();
    private readonly TextBox _box;
    private bool _syncing;

    public RatingBar()
    {
        Orientation = Orientation.Horizontal;
        Background = Brushes.Transparent;
        _box = new TextBox
        {
            Width = 58, Margin = new Thickness(8, 0, 0, 0), Padding = new Thickness(6, 3, 6, 3), HorizontalContentAlignment = HorizontalAlignment.Center,
            FontWeight = FontWeights.SemiBold, MaxLength = 5, VerticalAlignment = VerticalAlignment.Center,
            ToolTip = "Оценка от 1 до 10 с десятыми долями, например 7,5.\nEnter — сохранить, Esc — отменить, ↑/↓ или колесо мыши — ±0,1 (с Shift — ±1).",
        };
        _box.KeyDown += OnBoxKey;
        _box.PreviewKeyDown += OnBoxPreviewKey;
        _box.LostKeyboardFocus += (_, _) => Commit();
        _box.MouseWheel += (_, e) => { Step(e.Delta > 0 ? 1 : -1); e.Handled = true; };
        _box.GotKeyboardFocus += (_, _) => _box.SelectAll();
        // Щелчок мышью по неактивному полю ставит курсор и снимает выделение — выделяем всё, чтобы новое число заменило старое
        _box.PreviewMouseLeftButtonDown += (_, e) =>
        {
            if (_box.IsKeyboardFocusWithin) return;
            _box.Focus();
            _box.SelectAll();
            e.Handled = true;
        };
        Loaded += (_, _) => Build();
        MouseLeave += (_, _) => Paint(null);
    }

    private void Build()
    {
        if (_cells.Count > 0) return;
        for (int i = 1; i <= 10; i++)
        {
            var n = i;
            var cell = new Border
            {
                Width = 24, Height = 26, CornerRadius = new CornerRadius(5), Margin = new Thickness(0, 0, 3, 0), Cursor = Cursors.Hand,
                Child = new TextBlock { Text = n.ToString(), FontSize = 12.5, FontWeight = FontWeights.SemiBold, HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center },
                ToolTip = $"{n} из 10",
            };
            cell.MouseEnter += (_, _) => Paint(n);
            cell.MouseLeftButtonUp += (_, e) => { Value = n; e.Handled = true; };
            _cells.Add(cell);
            Children.Add(cell);
        }
        Children.Add(_box);
        Children.Add(new TextBlock { Text = "/ 10", Margin = new Thickness(6, 0, 0, 0), VerticalAlignment = VerticalAlignment.Center, Opacity = 0.6 });
        Sync();
    }

    private void Sync()
    {
        _syncing = true;
        _box.Text = Value is double v ? v.ToString("0.0", CultureInfo.GetCultureInfo("ru-RU")) : "";
        _box.ClearValue(Control.BorderBrushProperty);
        _syncing = false;
        Paint(null);
    }

    private void Paint(int? hover)
    {
        if (_cells.Count == 0) return;
        var v = hover ?? (Value is double d ? (int)Math.Floor(d) : 0);
        for (int i = 0; i < _cells.Count; i++)
        {
            var on = i < v;
            _cells[i].SetResourceReference(Border.BackgroundProperty, on ? "AccentBrush" : "ChipBrush");
            var tb = (TextBlock)_cells[i].Child;
            if (on) tb.Foreground = Brushes.White; else tb.SetResourceReference(TextBlock.ForegroundProperty, "SubTextBrush");
            _cells[i].Opacity = hover != null && on ? 0.8 : 1;
        }
    }

    private static bool TryParse(string s, out double? v)
    {
        v = null;
        s = s.Trim().Replace(',', '.');
        if (s.Length == 0) return true; // пустое поле — оценка снята
        if (!double.TryParse(s, NumberStyles.Float, CultureInfo.InvariantCulture, out var d)) return false;
        v = Game.NormalizeRating(d);
        return v != null;
    }

    private void Commit()
    {
        if (_syncing) return;
        if (TryParse(_box.Text, out var v))
        {
            if (v != Value) Value = v;
            else Sync();
        }
        else
        {
            _box.SetResourceReference(Control.BorderBrushProperty, "DangerBrush");
            Dispatcher.BeginInvoke(Sync, System.Windows.Threading.DispatcherPriority.Background);
        }
    }

    private void Step(int dir)
    {
        var step = (Keyboard.Modifiers & ModifierKeys.Shift) != 0 ? 1.0 : 0.1;
        TryParse(_box.Text, out var cur);
        var baseV = cur ?? Value ?? (dir > 0 ? 0.9 : 10.1);
        Value = Game.NormalizeRating(Math.Clamp(baseV + dir * step, 1.0, 10.0));
        _box.SelectAll();
    }

    private void OnBoxPreviewKey(object sender, KeyEventArgs e)
    {
        if (e.Key == Key.Up) { Step(1); e.Handled = true; }
        else if (e.Key == Key.Down) { Step(-1); e.Handled = true; }
    }

    private void OnBoxKey(object sender, KeyEventArgs e)
    {
        if (e.Key == Key.Enter) { Commit(); _box.SelectAll(); e.Handled = true; }
        else if (e.Key == Key.Escape) { Sync(); Keyboard.ClearFocus(); e.Handled = true; }
    }
}
