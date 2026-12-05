using System.Windows;
using System.Windows.Controls;
using System.Windows.Data;
using Fluo.Core.Launch;

namespace Fluo.App.Dialogs;

/// <summary>Ручной выбор окна игры, если автоопределение не справилось. Окна процессов игры показываются первыми.</summary>
public sealed class WindowPickerDialog
{
    private readonly HashSet<uint> _gamePids;
    public WindowInfo? Selected { get; private set; }

    public WindowPickerDialog(HashSet<uint> gamePids) => _gamePids = gamePids;

    public int ShowFor()
    {
        var all = WindowFinder.EnumerateTopLevel(null, includeMinimized: true)
            .OrderByDescending(w => _gamePids.Contains(w.Pid))
            .ThenByDescending(w => w.Rect.Width * w.Rect.Height)
            .ToList();

        var list = new ListBox
        {
            Style = (Style)Application.Current.FindResource("PlainListBox"),
            ItemContainerStyle = (Style)Application.Current.FindResource("RowItem"),
            Height = 380, Width = 560, ItemsSource = all,
        };
        var tpl = new DataTemplate();
        var sp = new FrameworkElementFactory(typeof(StackPanel));
        var t1 = new FrameworkElementFactory(typeof(TextBlock));
        t1.SetBinding(TextBlock.TextProperty, new Binding(nameof(WindowInfo.Display)));
        t1.SetValue(TextBlock.FontWeightProperty, FontWeights.SemiBold);
        t1.SetValue(TextBlock.TextTrimmingProperty, TextTrimming.CharacterEllipsis);
        var t2 = new FrameworkElementFactory(typeof(TextBlock));
        t2.SetBinding(TextBlock.TextProperty, new Binding(nameof(WindowInfo.Details)));
        t2.SetValue(TextBlock.ForegroundProperty, Application.Current.FindResource("MutedBrush"));
        t2.SetValue(TextBlock.FontSizeProperty, 11.5);
        sp.AppendChild(t1);
        sp.AppendChild(t2);
        tpl.VisualTree = sp;
        list.ItemTemplate = tpl;
        if (all.Count > 0 && _gamePids.Contains(all[0].Pid)) list.SelectedIndex = 0;

        var body = new StackPanel();
        body.Children.Add(new TextBlock
        {
            Text = "Выберите окно запущенной игры. Оно будет использоваться для оверлея, масштабирования, сворачивания и закрытия. " +
                   "Окна процессов этой игры показаны первыми.",
            TextWrapping = TextWrapping.Wrap, MaxWidth = 560, Margin = new Thickness(0, 0, 0, 10),
            Foreground = (System.Windows.Media.Brush)Application.Current.FindResource("SubTextBrush"),
        });
        body.Children.Add(list);

        var d = new DialogWindow { Heading = "Выбор окна игры", BodyContent = body };
        d.AddButton("Отмена", -1);
        var ok = d.AddButton("Выбрать", 1, "accent", true);
        ok.IsEnabled = list.SelectedItem != null;
        list.SelectionChanged += (_, _) => ok.IsEnabled = list.SelectedItem != null;
        list.MouseDoubleClick += (_, _) => { if (list.SelectedItem != null) { Selected = (WindowInfo)list.SelectedItem; d.DialogResult = true; } };
        var r = d.ShowFor();
        if (r == 1) Selected = list.SelectedItem as WindowInfo;
        return Selected != null ? 1 : -1;
    }
}
