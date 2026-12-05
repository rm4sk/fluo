using System.Windows.Controls;
using System.Windows.Input;

namespace Fluo.App.Views.SettingsSections;

/// <summary>Разделы «Внешний вид», «Библиотека», «VNDB», «Запуск игр», «Учёт времени», «Скриншоты», «Оверлей». DataContext — SettingsViewModel.</summary>
public partial class GeneralSections : UserControl
{
    public GeneralSections() { InitializeComponent(); }

    /// <summary>Enter в поле цвета (#RRGGBB) применяет цвет сразу, не дожидаясь потери фокуса.</summary>
    private void OnHexKeyDown(object sender, KeyEventArgs e)
    {
        if (e.Key != Key.Enter || sender is not TextBox tb) return;
        tb.GetBindingExpression(TextBox.TextProperty)?.UpdateSource();
        tb.SelectAll();
        e.Handled = true;
    }
}
