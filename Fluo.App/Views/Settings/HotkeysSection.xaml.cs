using System.Windows.Controls;
using System.Windows.Input;
using Fluo.App.Services;
using Fluo.App.ViewModels;

namespace Fluo.App.Views.SettingsSections;

/// <summary>Раздел «Горячие клавиши». DataContext — SettingsViewModel.</summary>
public partial class HotkeysSection : UserControl
{
    public HotkeysSection() { InitializeComponent(); }

    private void OnHotkeyChanged(object? sender, EventArgs e) => (DataContext as SettingsViewModel)?.OnHotkeyEdited();

    // Пока поле ввода сочетания в фокусе, глобальные горячие клавиши Fluo сняты —
    // иначе уже назначенное сочетание перехватывалось бы системой и не доходило до поля.
    private void OnBoxFocus(object sender, KeyboardFocusChangedEventArgs e) => AppServices.Hotkeys.UnregisterAll();

    private void OnBoxLostFocus(object sender, KeyboardFocusChangedEventArgs e)
    {
        if (AppServices.Runtime.Running.Count == 0) AppServices.Hotkeys.Apply(AppServices.Settings.Current.Hotkeys, AppServices.Settings.Current.HotkeysEnabled);
        else AppServices.Runtime.ApplyHotkeys();
    }
}
