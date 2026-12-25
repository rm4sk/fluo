using System.Globalization;
using System.Windows.Controls;
using System.Windows.Data;

namespace Fluo.App.Views.SettingsSections;

public sealed class PaletteColumns : IValueConverter
{
    public object Convert(object value, Type targetType, object parameter, CultureInfo culture)
    {
        double width = value is double d ? d : 0;
        // Обе группы тем используют ширину всей сетки и перестраиваются одновременно.
        return width >= 696 ? 2 : 1;
    }

    public object ConvertBack(object value, Type targetType, object parameter, CultureInfo culture) => Binding.DoNothing;
}

/// <summary>Разделы «Внешний вид», «Библиотека», «VNDB», «Запуск игр», «Учёт времени», «Скриншоты», «Оверлей». DataContext — SettingsViewModel.</summary>
public partial class GeneralSections : UserControl
{
    public GeneralSections() { InitializeComponent(); }
}
