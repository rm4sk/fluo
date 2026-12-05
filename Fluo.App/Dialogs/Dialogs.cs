using System.Windows;
using System.Windows.Controls;
using Microsoft.Win32;

namespace Fluo.App.Dialogs;

public static class Dialogs
{
    private static TextBlock Text(string s) => new()
    {
        Text = s, TextWrapping = TextWrapping.Wrap, MaxWidth = 560, LineHeight = 20,
        Foreground = (System.Windows.Media.Brush)Application.Current.FindResource("SubTextBrush"),
    };

    public static void Info(string title, string message)
    {
        var d = new DialogWindow { Heading = title, BodyContent = Text(message) };
        d.AddButton("OK", 0, "accent", true);
        d.ShowFor();
    }

    public static void Error(string title, string message)
    {
        var sp = new StackPanel { Orientation = Orientation.Horizontal };
        sp.Children.Add(new TextBlock
        {
            Text = "\uE783", FontFamily = (System.Windows.Media.FontFamily)Application.Current.FindResource("IconFont"), FontSize = 22,
            Foreground = (System.Windows.Media.Brush)Application.Current.FindResource("DangerBrush"), Margin = new Thickness(0, 0, 14, 0), VerticalAlignment = VerticalAlignment.Top,
        });
        sp.Children.Add(Text(message));
        var d = new DialogWindow { Heading = title, BodyContent = sp };
        d.AddButton("OK", 0, "accent", true);
        d.ShowFor();
    }

    public static bool Confirm(string title, string message, string ok = "Да", string cancel = "Отмена", bool danger = false)
        => ConfirmWithCheck(title, message, null, false, ok, cancel, danger).ok;

    public static (bool ok, bool check) ConfirmWithCheck(string title, string message, string? checkText, bool checkDefault,
        string ok = "Да", string cancel = "Отмена", bool danger = false)
    {
        var sp = new StackPanel();
        sp.Children.Add(Text(message));
        CheckBox? cb = null;
        if (checkText != null)
        {
            cb = new CheckBox { Content = checkText, IsChecked = checkDefault, Margin = new Thickness(0, 14, 0, 0) };
            sp.Children.Add(cb);
        }
        var d = new DialogWindow { Heading = title, BodyContent = sp };
        d.AddButton(cancel, -1);
        d.AddButton(ok, 1, danger ? "danger" : "accent", true);
        var r = d.ShowFor();
        return (r == 1, cb?.IsChecked == true);
    }

    /// <summary>Выбор из нескольких вариантов. Возвращает индекс кнопки или -1.</summary>
    public static int Choose(string title, string message, params string[] buttons)
    {
        var d = new DialogWindow { Heading = title, BodyContent = Text(message) };
        for (int i = 0; i < buttons.Length; i++) d.AddButton(buttons[i], i, i == buttons.Length - 1 ? "accent" : null, i == buttons.Length - 1);
        return d.ShowFor();
    }

    public static string? Input(string title, string prompt, string initial = "")
    {
        var sp = new StackPanel { Width = 420 };
        sp.Children.Add(Text(prompt));
        var tb = new TextBox { Text = initial, Margin = new Thickness(0, 10, 0, 0) };
        sp.Children.Add(tb);
        var d = new DialogWindow { Heading = title, BodyContent = sp };
        d.AddButton("Отмена", -1);
        d.AddButton("OK", 1, "accent", true);
        d.Loaded += (_, _) => { tb.Focus(); tb.SelectAll(); };
        d.CanClose = r => r < 0 || !string.IsNullOrWhiteSpace(tb.Text);
        return d.ShowFor() == 1 ? tb.Text.Trim() : null;
    }

    public static string? PickFolder(string title, string? initial = null)
    {
        var dlg = new OpenFolderDialog { Title = title, Multiselect = false };
        if (!string.IsNullOrEmpty(initial) && System.IO.Directory.Exists(initial)) dlg.InitialDirectory = initial;
        return dlg.ShowDialog(DialogWindow.ActiveOwner()) == true ? dlg.FolderName : null;
    }

    public static string[]? PickFolders(string title)
    {
        var dlg = new OpenFolderDialog { Title = title, Multiselect = true };
        return dlg.ShowDialog(DialogWindow.ActiveOwner()) == true ? dlg.FolderNames : null;
    }

    public static string? PickFile(string title, string filter, string? initialDir = null)
    {
        var dlg = new OpenFileDialog { Title = title, Filter = filter, CheckFileExists = true };
        if (!string.IsNullOrEmpty(initialDir) && System.IO.Directory.Exists(initialDir)) dlg.InitialDirectory = initialDir;
        return dlg.ShowDialog(DialogWindow.ActiveOwner()) == true ? dlg.FileName : null;
    }

    public static string[]? PickFiles(string title, string filter)
    {
        var dlg = new OpenFileDialog { Title = title, Filter = filter, Multiselect = true, CheckFileExists = true };
        return dlg.ShowDialog(DialogWindow.ActiveOwner()) == true ? dlg.FileNames : null;
    }

    public static string? SaveFile(string title, string filter, string fileName, string? initialDir = null)
    {
        var dlg = new SaveFileDialog { Title = title, Filter = filter, FileName = fileName, OverwritePrompt = true };
        if (!string.IsNullOrEmpty(initialDir) && System.IO.Directory.Exists(initialDir)) dlg.InitialDirectory = initialDir;
        return dlg.ShowDialog(DialogWindow.ActiveOwner()) == true ? dlg.FileName : null;
    }

    public const string ImageFilter = "Изображения|*.jpg;*.jpeg;*.png;*.webp;*.bmp;*.gif|Все файлы|*.*";
}
