using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using Fluo.App.Services;

namespace Fluo.App.Dialogs;

/// <summary>Универсальное окно диалога в стиле приложения.</summary>
public partial class DialogWindow : Window
{
    public int Result { get; private set; } = -1;
    public Func<int, bool>? CanClose { get; set; }

    public DialogWindow()
    {
        InitializeComponent();
        SourceInitialized += (_, _) =>
        {
            ThemeManager.ApplyTitleBar(this);
            UiLocalizer.Attach(this);
        };
        PreviewKeyDown += (_, e) =>
        {
            if (e.Key == Key.Escape) { Result = -1; Close(); }
        };
    }

    public string Heading { set => TitleText.Text = value; }
    public object? BodyContent { set => Body.Content = value; }
    public object? FooterContent { set => FooterLeft.Content = value; }

    /// <summary>Добавляет кнопку; style: "accent" | "danger" | null.</summary>
    public Button AddButton(string text, int result, string? style = null, bool isDefault = false)
    {
        var b = new Button { Content = text, Margin = new Thickness(8, 0, 0, 0), MinWidth = 96, IsDefault = isDefault };
        if (style == "accent") b.Style = (Style)FindResource("AccentButton");
        else if (style == "danger") b.Style = (Style)FindResource("DangerButton");
        b.Click += (_, _) =>
        {
            if (CanClose != null && !CanClose(result)) return;
            Result = result;
            DialogResult = result >= 0;
        };
        Buttons.Children.Add(b);
        return b;
    }

    private void OnCloseClick(object sender, RoutedEventArgs e)
    {
        Result = -1;
        Close();
    }

    public static Window? ActiveOwner()
    {
        var app = Application.Current;
        var w = app?.Windows.OfType<Window>().FirstOrDefault(x => x.IsActive && x is not Overlay.OverlayWindow) ?? app?.MainWindow;
        return w is { IsLoaded: true, IsVisible: true } ? w : null;
    }

    public int ShowFor(Window? owner = null)
    {
        owner ??= ActiveOwner();
        if (owner != null && owner != this) { Owner = owner; }
        else { WindowStartupLocation = WindowStartupLocation.CenterScreen; Topmost = true; }
        ShowDialog();
        return Result;
    }
}
