using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using Fluo.App.Services;
using Fluo.Core.Models;

namespace Fluo.App.Dialogs;

/// <summary>Выбор релиза VNDB для игры: язык (с пометкой машинного перевода), Relation, издатель/переводчик.</summary>
public static class ReleasePickerDialog
{
    public enum Result { Cancel, Picked, Cleared }

    public static string RelationName(string? rtype) => rtype switch
    {
        "complete" => "Полная версия",
        "partial" => "Частичная версия",
        "trial" => "Пробная версия",
        _ => rtype ?? "—",
    };

    public static string LanguagesText(ReleaseInfo r) =>
        r.Languages.Count == 0 ? "язык не указан" : string.Join(", ", r.Languages.Select(Format.Language)) + (r.Mtl ? " (машинный перевод)" : "");

    public static (Result result, ReleaseInfo? release) Show(string gameTitle, IReadOnlyList<ReleaseInfo> releases, string? currentId)
    {
        Brush Res(string k) => (Brush)Application.Current.FindResource(k);

        var langs = releases.SelectMany(r => r.Languages).Distinct().OrderBy(l => l == "ru" ? 0 : l == "en" ? 1 : l == "ja" ? 3 : 2).ThenBy(Format.Language).ToList();
        var langBox = new ComboBox { Width = 220, Margin = new Thickness(0, 0, 12, 0) };
        langBox.Items.Add(new ComboBoxItem { Content = "Все языки", Tag = "" });
        foreach (var l in langs) langBox.Items.Add(new ComboBoxItem { Content = Format.Language(l), Tag = l });
        var mtlOnly = new CheckBox { Content = "Только машинные", VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(0, 0, 12, 0) };
        var hideTrial = new CheckBox { Content = "Скрыть пробные", IsChecked = true, VerticalAlignment = VerticalAlignment.Center };

        var list = new ListBox
        {
            Style = (Style)Application.Current.FindResource("PlainListBox"),
            ItemContainerStyle = (Style)Application.Current.FindResource("RowItem"),
            Width = 720, Height = 420,
        };
        ScrollViewer.SetHorizontalScrollBarVisibility(list, ScrollBarVisibility.Disabled);

        FrameworkElement Row(ReleaseInfo r)
        {
            var sp = new StackPanel { Tag = r, Margin = new Thickness(0, 2, 0, 2) };
            var head = new DockPanel();
            var date = new TextBlock { Text = string.IsNullOrEmpty(r.Released) ? "" : Format.Released(r.Released), Foreground = Res("MutedBrush"), FontSize = 11.5, Margin = new Thickness(12, 0, 0, 0) };
            DockPanel.SetDock(date, Dock.Right);
            head.Children.Add(date);
            head.Children.Add(new TextBlock
            {
                Text = (r.Id == currentId ? "✓ " : "") + r.Title,
                FontWeight = FontWeights.SemiBold, TextTrimming = TextTrimming.CharacterEllipsis,
                Foreground = r.Id == currentId ? Res("AccentBrush") : Res("TextBrush"),
            });
            sp.Children.Add(head);
            var parts = new List<string> { LanguagesText(r), RelationName(r.Rtype) };
            if (r.Publishers.Count > 0) parts.Add("Переводчик: " + string.Join(", ", r.Publishers));
            if (r.Patch) parts.Add("патч");
            if (!r.Official) parts.Add("неофициальный");
            if (r.Freeware) parts.Add("бесплатно");
            sp.Children.Add(new TextBlock
            {
                Text = string.Join("  ·  ", parts), FontSize = 11.5, TextWrapping = TextWrapping.Wrap,
                Foreground = r.Mtl ? Res("WarningBrush") : Res("SubTextBrush"),
            });
            return sp;
        }

        void Fill()
        {
            var lang = (langBox.SelectedItem as ComboBoxItem)?.Tag as string ?? "";
            var sel = (list.SelectedItem as FrameworkElement)?.Tag as ReleaseInfo;
            list.Items.Clear();
            foreach (var r in releases)
            {
                if (lang != "" && !r.Languages.Contains(lang)) continue;
                if (mtlOnly.IsChecked == true && !r.Mtl) continue;
                if (hideTrial.IsChecked == true && r.Rtype == "trial" && r.Id != currentId) continue;
                var row = Row(r);
                list.Items.Add(row);
                if (sel != null ? r.Id == sel.Id : r.Id == currentId) list.SelectedItem = row;
            }
            if (list.SelectedIndex < 0 && list.Items.Count > 0) list.SelectedIndex = 0;
        }

        // По умолчанию — язык выбранного релиза, иначе русский, если он есть
        var current = releases.FirstOrDefault(r => r.Id == currentId);
        var defLang = current?.Languages.FirstOrDefault() ?? (langs.Contains("ru") ? "ru" : "");
        langBox.SelectedIndex = Math.Max(0, langs.IndexOf(defLang) + 1);
        langBox.SelectionChanged += (_, _) => Fill();
        mtlOnly.Click += (_, _) => Fill();
        hideTrial.Click += (_, _) => Fill();
        Fill();

        var bar = new StackPanel { Orientation = Orientation.Horizontal, Margin = new Thickness(0, 0, 0, 10) };
        bar.Children.Add(langBox);
        bar.Children.Add(mtlOnly);
        bar.Children.Add(hideTrial);

        var body = new StackPanel();
        body.Children.Add(new TextBlock
        {
            Text = $"Релизов в VNDB: {releases.Count}. Выберите издание, в которое вы играете, — например перевод (в том числе машинный). " +
                   "Под названием игры будут показаны язык, Relation и переводчик (Publisher релиза).",
            TextWrapping = TextWrapping.Wrap, MaxWidth = 720, Margin = new Thickness(0, 0, 0, 10), Foreground = Res("SubTextBrush"),
        });
        body.Children.Add(bar);
        body.Children.Add(list);

        var d = new DialogWindow { Heading = "Релиз VNDB — " + gameTitle, BodyContent = body };
        d.AddButton("Отмена", -1);
        if (currentId != null) d.AddButton("Сбросить выбор", 2);
        d.AddButton("Выбрать", 1, "accent", true);
        list.MouseDoubleClick += (_, _) => { if (list.SelectedItem != null) d.DialogResult = true; };
        var res = d.ShowFor();
        if (res == 2) return (Result.Cleared, null);
        // двойной щелчок закрывает окно с DialogResult=true, не меняя Result (-1)
        if (res != 1 && !(res == -1 && d.DialogResult == true)) return (Result.Cancel, null);
        return (list.SelectedItem as FrameworkElement)?.Tag is ReleaseInfo picked ? (Result.Picked, picked) : (Result.Cancel, null);
    }
}
