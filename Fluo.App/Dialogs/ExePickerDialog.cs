using System.Windows;
using System.Windows.Controls;
using Fluo.App.Services;
using Fluo.Core.Library;

namespace Fluo.App.Dialogs;

/// <summary>Выбор исполняемого файла, если найдено несколько равноценных кандидатов.</summary>
public sealed class ExePickerDialog
{
    private readonly string _folder;
    private readonly DetectionResult _det;

    public ExePickerDialog(string folder, DetectionResult det) { _folder = folder; _det = det; }

    public ExeCandidate? ShowFor()
    {
        var list = new ListBox
        {
            Style = (Style)Application.Current.FindResource("PlainListBox"),
            ItemContainerStyle = (Style)Application.Current.FindResource("RowItem"),
            Width = 560, MaxHeight = 360,
        };
        foreach (var c in _det.Candidates)
        {
            var sp = new StackPanel { Tag = c };
            sp.Children.Add(new TextBlock { Text = c.RelativePath, FontWeight = FontWeights.SemiBold });
            sp.Children.Add(new TextBlock
            {
                Text = $"{Format.FileSize(c.Size)}{(c.Reasons.Count > 0 ? " · " + string.Join(", ", c.Reasons) : "")}",
                FontSize = 11.5, Foreground = (System.Windows.Media.Brush)Application.Current.FindResource("MutedBrush"),
            });
            list.Items.Add(sp);
        }
        list.SelectedIndex = 0;
        var body = new StackPanel();
        body.Children.Add(new TextBlock
        {
            Text = $"Движок: {_det.Engine}. Найдено несколько исполняемых файлов — выберите тот, что запускает игру.\nВыбор можно изменить позже в настройках запуска.",
            TextWrapping = TextWrapping.Wrap, MaxWidth = 560, Margin = new Thickness(0, 0, 0, 10),
            Foreground = (System.Windows.Media.Brush)Application.Current.FindResource("SubTextBrush"),
        });
        body.Children.Add(list);
        var d = new DialogWindow { Heading = "Исполняемый файл — " + System.IO.Path.GetFileName(_folder), BodyContent = body };
        d.AddButton("Отмена", -1);
        d.AddButton("Выбрать", 1, "accent", true);
        list.MouseDoubleClick += (_, _) => d.DialogResult = true;
        var r = d.ShowFor();
        if (r != 1 && d.DialogResult != true) return null;
        return (list.SelectedItem as StackPanel)?.Tag as ExeCandidate;
    }
}
