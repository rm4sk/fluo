using System.Windows.Media;
using CommunityToolkit.Mvvm.ComponentModel;
using Fluo.App.Services;

namespace Fluo.App.ViewModels;

/// <summary>Карточка готовой темы в настройках (превью собирается из палитры темы).</summary>
public sealed partial class ThemeCardVm : ObservableObject
{
    private readonly Action<string> _select;
    public ThemeCardVm(ThemeDef def, bool selected, Action<string> select)
    {
        Def = def;
        _isSelected = selected;
        _select = select;
    }

    public ThemeDef Def { get; }
    public string Id => Def.Id;
    public string Name => Def.Name;
    public Brush Card => Br(Def.Card);
    public Brush Line => Br(Def.Line);
    public Brush Text => Br(Def.Text);
    public Brush Accent => Br(Def.Accent);
    public Brush Accent2 => Br(Def.Accent2);
    public Brush OnAccent => Frozen(ThemeManager.Ink(((SolidColorBrush)Accent).Color));
    public string Hint => $"{Name} • {(Def.IsDark ? "Тёмная" : "Светлая")}{(Def.Gradient == null ? "" : " с градиентом")}\n{Def.Accent}   {Def.Accent2}";

    [ObservableProperty] private bool _isSelected;
    partial void OnIsSelectedChanged(bool value) { if (value) _select(Id); }

    private static Brush Br(string hex) => Frozen((Color)ColorConverter.ConvertFromString(hex));
    private static Brush Frozen(Color c) { var b = new SolidColorBrush(c); b.Freeze(); return b; }
}

public sealed partial class SettingsViewModel
{
    private List<ThemeCardVm>? _themeCards;
    public IReadOnlyList<ThemeCardVm> ThemeCards => _themeCards ??= ThemeManager.Themes
        .Select(t => ThemeManager.WithSavedAccents(t, S))
        .Select(t => new ThemeCardVm(t, t.Id == ThemeManager.Current, SelectTheme)).ToList();

    public IEnumerable<ThemeCardVm> LightThemes => ThemeCards.Where(card => !card.Def.IsDark);
    public IEnumerable<ThemeCardVm> DarkThemes => ThemeCards.Where(card => card.Def.IsDark);

    public string CurrentThemeName => ThemeManager.Find(S.Theme).Name;

    private void SelectTheme(string id)
    {
        if (S.Theme != id)
        {
            S.Theme = id;
            ThemeManager.ApplySettings(S);
            SaveNow();
        }
        foreach (var card in ThemeCards)
            if (card.Id != id && card.IsSelected) card.IsSelected = false;
        OnPropertyChanged(nameof(CurrentThemeName));
    }
}
