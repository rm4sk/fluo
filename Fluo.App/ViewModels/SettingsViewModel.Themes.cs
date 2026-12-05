using System.Windows.Media;
using CommunityToolkit.Mvvm.ComponentModel;
using CommunityToolkit.Mvvm.Input;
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
    public Brush Bg => Br(Def.Bg);
    public Brush Sidebar => Br(Def.Sidebar);
    public Brush Card => Br(Def.Card);
    public Brush Line => Br(Def.Line);
    public Brush Text => Br(Def.Text);
    public Brush Accent => Br(Def.Accent);
    public Brush Accent2 => Br(Def.Accent2);

    [ObservableProperty] private bool _isSelected;
    partial void OnIsSelectedChanged(bool value) { if (value) _select(Id); }

    private static Brush Br(string hex) { var b = new SolidColorBrush((Color)ColorConverter.ConvertFromString(hex)); b.Freeze(); return b; }
}

/// <summary>Образец цвета в редакторе акцента.</summary>
public sealed record SwatchVm(string Hex, Brush Brush);

public sealed partial class SettingsViewModel
{
    private List<ThemeCardVm>? _themeCards;
    public IReadOnlyList<ThemeCardVm> ThemeCards => _themeCards ??= ThemeManager.Themes
        .Select(t => new ThemeCardVm(t, t.Id == ThemeManager.Current, SelectTheme)).ToList();

    public IReadOnlyList<SwatchVm> AccentSwatches { get; } = ThemeManager.AccentSwatches
        .Select(h => { var b = new SolidColorBrush((Color)ColorConverter.ConvertFromString(h)); b.Freeze(); return new SwatchVm(h, b); }).ToList();

    private void SelectTheme(string id)
    {
        if (S.Theme != id) { S.Theme = id; SaveNow(); }
        foreach (var c in ThemeCards) if (c.Id != id && c.IsSelected) c.IsSelected = false;
        ReapplyTheme();
    }

    private void ReapplyTheme()
    {
        ThemeManager.Apply(S.Theme, S.ThemeAccent, S.ThemeAccent2);
        OnPropertyChanged(nameof(AccentHex));
        OnPropertyChanged(nameof(Accent2Hex));
        OnPropertyChanged(nameof(AccentPreview));
        OnPropertyChanged(nameof(Accent2Preview));
        OnPropertyChanged(nameof(HasCustomAccent));
    }

    /// <summary>Действующий акцент (#RRGGBB): пользовательский или цвет темы.</summary>
    public string AccentHex
    {
        get => S.ThemeAccent ?? ThemeManager.Find(S.Theme).Accent;
        set => SetAccent(value, second: false);
    }

    public string Accent2Hex
    {
        get => S.ThemeAccent2 ?? ThemeManager.Find(S.Theme).Accent2;
        set => SetAccent(value, second: true);
    }

    public Brush AccentPreview => Preview(AccentHex);
    public Brush Accent2Preview => Preview(Accent2Hex);
    public bool HasCustomAccent => S.ThemeAccent != null || S.ThemeAccent2 != null;

    private static Brush Preview(string hex)
    {
        var b = new SolidColorBrush(ThemeManager.TryParse(hex, out var c) ? c : Colors.Gray);
        b.Freeze();
        return b;
    }

    private void SetAccent(string? value, bool second)
    {
        if (!ThemeManager.TryParse(value, out var c))
        {
            // Неверный ввод — вернуть отображение текущего значения
            OnPropertyChanged(second ? nameof(Accent2Hex) : nameof(AccentHex));
            return;
        }
        var hex = ThemeManager.ToHex(c);
        var def = ThemeManager.Find(S.Theme);
        // Цвет, совпадающий с цветом темы, не храним — тогда при смене темы акцент тоже сменится
        var stored = string.Equals(hex, second ? def.Accent2 : def.Accent, StringComparison.OrdinalIgnoreCase) ? null : hex;
        if (second) S.ThemeAccent2 = stored; else S.ThemeAccent = stored;
        SaveNow();
        ReapplyTheme();
    }

    [RelayCommand] private void PickAccent(string hex) => SetAccent(hex, second: false);
    [RelayCommand] private void PickAccent2(string hex) => SetAccent(hex, second: true);

    [RelayCommand]
    private void ResetAccents()
    {
        S.ThemeAccent = null;
        S.ThemeAccent2 = null;
        SaveNow();
        ReapplyTheme();
    }
}
