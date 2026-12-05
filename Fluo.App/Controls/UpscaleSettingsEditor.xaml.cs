using System.Windows;
using System.Windows.Controls;
using Fluo.App.Services;
using Fluo.App.ViewModels;
using Fluo.Core.Models;

namespace Fluo.App.Controls;

/// <summary>Редактор параметров масштабирования (DataContext — UpscaleSettings). Используется в настройках и на странице игры.</summary>
public partial class UpscaleSettingsEditor : UserControl
{
    /// <summary>Вызывается при любом изменении значения.</summary>
    public event EventHandler? Changed;

    private static readonly (string Name, int W, int H)[] Presets =
    {
        ("Весь монитор", 0, 0), ("1280 × 720", 1280, 720), ("1600 × 900", 1600, 900), ("1920 × 1080", 1920, 1080),
        ("2560 × 1440", 2560, 1440), ("3840 × 2160", 3840, 2160),
    };

    public UpscaleSettingsEditor()
    {
        InitializeComponent();
        AlgoBox.ItemsSource = AppServices.Runtime.AlgorithmOptions;
        ModeBox.ItemsSource = UpscaleAlgorithms.ScaleModes.Select(x => new Opt<string>(x.Id, x.Name)).ToList();
        CaptureBox.ItemsSource = UpscaleAlgorithms.CaptureMethods.Select(x => new Opt<string>(x.Id, x.Name)).ToList();
        PosBox.ItemsSource = Opt.OverlayPositions;
        PresetBox.ItemsSource = Presets.Select(p => p.Name).ToList();
        DataContextChanged += (_, _) => Refresh();
    }

    private UpscaleSettings? S => DataContext as UpscaleSettings;

    private void Refresh()
    {
        var a = AppServices.Runtime.AlgorithmOptions.FirstOrDefault(x => x.Id == S?.Algorithm);
        AlgoDesc.Text = a == null ? "" : a.Description + (a.Available ? "" : " (недоступен на этом GPU)");
        HotkeyGrid.IsEnabled = S?.UseCustomHotkeys == true;
        HotkeyGrid.Opacity = HotkeyGrid.IsEnabled ? 1 : 0.5;
        UpdateHotkeyWarnings();
    }

    private void UpdateHotkeyWarnings()
    {
        if (S == null || !S.UseCustomHotkeys) { HotkeyWarn.Text = ""; return; }
        var msgs = S.Hotkeys.InternalConflicts();
        foreach (var act in Enum.GetValues<HotkeyAction>())
        {
            var w = S.Hotkeys.Get(act).GameConflictWarning();
            if (w != null) msgs.Add($"{HotkeySet.ActionName(act)}: {w}");
        }
        HotkeyWarn.Text = string.Join("\n", msgs);
    }

    private void OnAnyChanged(object sender, RoutedEventArgs e)
    {
        if (!IsLoaded) return;
        Refresh();
        Changed?.Invoke(this, EventArgs.Empty);
    }

    private void OnCustomHotkeys(object sender, RoutedEventArgs e) => OnAnyChanged(sender, e);

    private void OnHotkeyChanged(object? sender, EventArgs e)
    {
        UpdateHotkeyWarnings();
        Changed?.Invoke(this, EventArgs.Empty);
    }

    private void OnPreset(object sender, SelectionChangedEventArgs e)
    {
        if (S == null || PresetBox.SelectedIndex < 0) return;
        var p = Presets[PresetBox.SelectedIndex];
        S.TargetWidth = p.W;
        S.TargetHeight = p.H;
        var dc = DataContext;
        DataContext = null;
        DataContext = dc;
        PresetBox.SelectedIndex = -1;
        Changed?.Invoke(this, EventArgs.Empty);
    }
}
