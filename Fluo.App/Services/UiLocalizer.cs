using System.Windows;
using System.Windows.Controls;
using System.Windows.Documents;
using System.Windows.Media;
using System.Windows.Threading;
using Fluo.App.Controls;

namespace Fluo.App.Services;

/// <summary>
/// Живой локализатор визуального дерева WPF: запоминает исходные русские строки в attached-свойстве
/// и подставляет перевод только для известных строк интерфейса (не затрагивая названия игр и пользовательский ввод).
/// При возврате на русский восстанавливает исходный текст мгновенно без перезапуска.
/// </summary>
public static class UiLocalizer
{
    private static readonly DependencyProperty OrigTextProperty =
        DependencyProperty.RegisterAttached("OrigText", typeof(string), typeof(UiLocalizer));
    private static readonly DependencyProperty OrigTitleProperty =
        DependencyProperty.RegisterAttached("OrigTitle", typeof(string), typeof(UiLocalizer));
    private static readonly DependencyProperty OrigDescProperty =
        DependencyProperty.RegisterAttached("OrigDesc", typeof(string), typeof(UiLocalizer));
    private static readonly DependencyProperty OrigTipProperty =
        DependencyProperty.RegisterAttached("OrigTip", typeof(string), typeof(UiLocalizer));
    private static readonly DependencyProperty AttachedProperty =
        DependencyProperty.RegisterAttached("Attached", typeof(bool), typeof(UiLocalizer));

    private static readonly HashSet<WeakReference<Window>> Windows = new();
    private static bool _hooked;

    public static void Attach(Window window)
    {
        if ((bool)window.GetValue(AttachedProperty)) return;
        window.SetValue(AttachedProperty, true);

        if (!_hooked)
        {
            _hooked = true;
            LocalizationService.LanguageChanged += RefreshAllWindows;
        }

        Windows.Add(new WeakReference<Window>(window));
        var debounce = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(90) };
        debounce.Tick += (_, _) =>
        {
            debounce.Stop();
            if (LocalizationService.CurrentLanguage != "ru")
                ApplyTree(window);
        };

        window.Loaded += (_, _) => ApplyTree(window);
        window.LayoutUpdated += (_, _) =>
        {
            if (LocalizationService.CurrentLanguage != "ru" && !debounce.IsEnabled)
                debounce.Start();
        };
        window.Closed += (_, _) => debounce.Stop();
    }

    public static void RefreshAllWindows()
    {
        var disp = Application.Current?.Dispatcher;
        if (disp == null) return;
        disp.BeginInvoke(() =>
        {
            foreach (var wr in Windows.ToList())
            {
                if (wr.TryGetTarget(out var win) && win.IsLoaded)
                    ApplyTree(win);
                else
                    Windows.Remove(wr);
            }
        });
    }

    public static void ApplyTree(DependencyObject root)
    {
        ApplyElement(root);
        int count = VisualTreeHelper.GetChildrenCount(root);
        for (int i = 0; i < count; i++)
            ApplyTree(VisualTreeHelper.GetChild(root, i));

        // Также проверяем открытый ContextMenu
        if (root is FrameworkElement { ContextMenu: { } cm })
            ApplyMenu(cm);
    }

    private static void ApplyMenu(ItemsControl menu)
    {
        foreach (var item in menu.Items)
        {
            if (item is MenuItem mi)
            {
                if (mi.Header is string hs)
                {
                    var orig = GetOrStore(mi, OrigTextProperty, hs);
                    var next = LocalizationService.CurrentLanguage == "ru"
                        ? orig
                        : (LocalizationService.TryTranslate(orig, out var tr) ? tr : orig);
                    if (next != hs) mi.Header = next;
                }
                ApplyMenu(mi);
            }
        }
    }

    private static void ApplyElement(DependencyObject el)
    {
        if (el is TextBox) return; // Никогда не трогаем ввод пользователя

        if (el is SettingRow row)
        {
            TranslateDp(row, SettingRow.TitleProperty, OrigTitleProperty, row.Title);
            TranslateDp(row, SettingRow.DescriptionProperty, OrigDescProperty, row.Description);
        }

        if (el is TextBlock tb)
        {
            if (tb.Inlines.Count > 1)
            {
                foreach (var inline in tb.Inlines.ToList())
                {
                    if (inline is Run run && !string.IsNullOrEmpty(run.Text))
                        TranslateRun(run);
                }
            }
            else if (!string.IsNullOrEmpty(tb.Text))
            {
                TranslateTextBlock(tb);
            }
        }
        else if (el is ContentControl cc && cc.Content is string cs && !string.IsNullOrEmpty(cs))
        {
            var orig = GetOrStore(cc, OrigTextProperty, cs);
            var next = LocalizationService.CurrentLanguage == "ru"
                ? orig
                : (LocalizationService.TryTranslate(orig, out var tr) ? tr : orig);
            if (next != cs) cc.Content = next;
        }

        if (el is FrameworkElement fe && fe.ToolTip is string tip && !string.IsNullOrEmpty(tip))
        {
            var orig = GetOrStore(fe, OrigTipProperty, tip);
            var next = LocalizationService.CurrentLanguage == "ru"
                ? orig
                : (LocalizationService.TryTranslate(orig, out var tr) ? tr : orig);
            if (next != tip) fe.ToolTip = next;
        }
    }

    private static void TranslateTextBlock(TextBlock tb)
    {
        var cur = tb.Text;
        var stored = tb.GetValue(OrigTextProperty) as string;

        // Если Binding обновил Text на новое русское значение (не совпадающее с текущим переводом) — обновляем исходник
        if (stored != null && LocalizationService.CurrentLanguage != "ru")
        {
            var expectedTr = LocalizationService.TryTranslate(stored, out var trPrev) ? trPrev : stored;
            if (cur != expectedTr && cur != stored && LocalizationService.TryTranslate(cur, out _))
                stored = cur;
        }
        stored ??= cur;
        if (LocalizationService.TryTranslate(stored, out var trNow))
        {
            tb.SetValue(OrigTextProperty, stored);
            if (cur != trNow) tb.SetCurrentValue(TextBlock.TextProperty, trNow);
        }
        else if (LocalizationService.CurrentLanguage == "ru" && tb.GetValue(OrigTextProperty) is string orig && cur != orig)
        {
            tb.SetCurrentValue(TextBlock.TextProperty, orig);
        }
    }

    private static void TranslateRun(Run run)
    {
        var cur = run.Text;
        var stored = run.GetValue(OrigTextProperty) as string ?? cur;
        if (LocalizationService.TryTranslate(stored, out var trNow))
        {
            run.SetValue(OrigTextProperty, stored);
            if (cur != trNow) run.SetCurrentValue(Run.TextProperty, trNow);
        }
        else if (LocalizationService.CurrentLanguage == "ru" && run.GetValue(OrigTextProperty) is string orig && cur != orig)
        {
            run.SetCurrentValue(Run.TextProperty, orig);
        }
    }

    private static void TranslateDp(DependencyObject obj, DependencyProperty dp, DependencyProperty origDp, string? current)
    {
        if (string.IsNullOrEmpty(current)) return;
        var stored = obj.GetValue(origDp) as string ?? current;
        if (LocalizationService.TryTranslate(stored, out var trNow))
        {
            obj.SetValue(origDp, stored);
            if (current != trNow) obj.SetCurrentValue(dp, trNow);
        }
        else if (LocalizationService.CurrentLanguage == "ru" && obj.GetValue(origDp) is string orig && current != orig)
        {
            obj.SetCurrentValue(dp, orig);
        }
    }

    private static string GetOrStore(DependencyObject obj, DependencyProperty origDp, string current)
    {
        if (obj.GetValue(origDp) is string stored) return stored;
        if (LocalizationService.TryTranslate(current, out _))
            obj.SetValue(origDp, current);
        return current;
    }
}
