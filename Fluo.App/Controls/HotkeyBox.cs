using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using Fluo.Core.Models;

namespace Fluo.App.Controls;

/// <summary>
/// Поле для назначения сочетания клавиш: щёлкните и нажмите комбинацию. Esc — отмена, Backspace/Delete — очистить.
/// Привязка: Hotkey="{Binding SomeHotkey}" (объект изменяется на месте, затем вызывается событие HotkeyChanged).
/// </summary>
public sealed class HotkeyBox : TextBox
{
    public static readonly DependencyProperty HotkeyProperty =
        DependencyProperty.Register(nameof(Hotkey), typeof(Hotkey), typeof(HotkeyBox), new PropertyMetadata(null, (d, _) => ((HotkeyBox)d).UpdateText()));

    public Hotkey? Hotkey
    {
        get => (Hotkey?)GetValue(HotkeyProperty);
        set => SetValue(HotkeyProperty, value);
    }

    public event EventHandler? HotkeyChanged;

    public HotkeyBox()
    {
        SetResourceReference(StyleProperty, typeof(TextBox)); // неявный стиль TextBox не применяется к наследникам
        IsReadOnly = true;
        IsReadOnlyCaretVisible = false;
        Cursor = Cursors.Hand;
        MinWidth = 180;
        ToolTip = "Щёлкните и нажмите сочетание клавиш. Backspace — очистить, Esc — отмена.";
        GotKeyboardFocus += (_, _) => Text = "Нажмите сочетание…";
        LostKeyboardFocus += (_, _) => UpdateText();
    }

    private void UpdateText() => Text = Hotkey?.ToString() ?? "Не назначено";

    protected override void OnPreviewKeyDown(KeyEventArgs e)
    {
        e.Handled = true;
        var key = e.Key == Key.System ? e.SystemKey : e.Key;
        if (key is Key.LeftCtrl or Key.RightCtrl or Key.LeftAlt or Key.RightAlt or Key.LeftShift or Key.RightShift or Key.LWin or Key.RWin)
            return;
        if (Hotkey == null) return;
        if (key == Key.Escape && Keyboard.Modifiers == ModifierKeys.None)
        {
            Keyboard.ClearFocus();
            return;
        }
        if ((key == Key.Back || key == Key.Delete) && Keyboard.Modifiers == ModifierKeys.None)
        {
            Hotkey.Key = 0;
            Hotkey.Modifiers = 0;
        }
        else
        {
            int mods = 0;
            var m = Keyboard.Modifiers;
            if (m.HasFlag(ModifierKeys.Control)) mods |= Hotkey.ModCtrl;
            if (m.HasFlag(ModifierKeys.Alt)) mods |= Hotkey.ModAlt;
            if (m.HasFlag(ModifierKeys.Shift)) mods |= Hotkey.ModShift;
            if (m.HasFlag(ModifierKeys.Windows)) mods |= Hotkey.ModWin;
            Hotkey.Modifiers = mods;
            Hotkey.Key = KeyInterop.VirtualKeyFromKey(key);
        }
        UpdateText();
        HotkeyChanged?.Invoke(this, EventArgs.Empty);
        Keyboard.ClearFocus();
    }
}
