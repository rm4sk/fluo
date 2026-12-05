using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Threading;
using Fluo.App.ViewModels;

namespace Fluo.App.Views.SettingsSections;

/// <summary>Раздел «Upscaler»: общие параметры, менеджер профилей и список алгоритмов. DataContext — SettingsViewModel.</summary>
public partial class UpscalerSection : UserControl
{
    public UpscalerSection() { InitializeComponent(); }

    private SettingsViewModel? Vm => DataContext as SettingsViewModel;

    private void OnEditorChanged(object? sender, EventArgs e) => Vm?.OnProfileEdited();

    // Поля ширины/высоты обновляют значение при потере фокуса — перепроверяем изменения после этого
    private void OnEditorLostFocus(object sender, KeyboardFocusChangedEventArgs e) =>
        Dispatcher.BeginInvoke(() => Vm?.OnProfileEdited(), DispatcherPriority.Background);
}
