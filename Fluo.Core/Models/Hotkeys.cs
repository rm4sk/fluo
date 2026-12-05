namespace Fluo.Core.Models;

public enum HotkeyAction
{
    ToggleUpscale,
    ToggleOverlay,
    MinimizeGame,
    RestoreGame,
    Screenshot,
}

/// <summary>Глобальное сочетание клавиш. Modifiers — флаги MOD_* WinAPI (Alt=1, Ctrl=2, Shift=4, Win=8).</summary>
public sealed class Hotkey
{
    public const int ModAlt = 1, ModCtrl = 2, ModShift = 4, ModWin = 8;

    public int Modifiers { get; set; }
    public int Key { get; set; }   // Virtual-key code, 0 = не назначено
    public bool Enabled { get; set; } = true;

    public bool IsEmpty => Key == 0;

    public Hotkey Clone() => new() { Modifiers = Modifiers, Key = Key, Enabled = Enabled };

    public bool SameCombination(Hotkey o) => !IsEmpty && Modifiers == o.Modifiers && Key == o.Key;

    public override string ToString()
    {
        if (IsEmpty) return "Не назначено";
        var parts = new List<string>();
        if ((Modifiers & ModCtrl) != 0) parts.Add("Ctrl");
        if ((Modifiers & ModAlt) != 0) parts.Add("Alt");
        if ((Modifiers & ModShift) != 0) parts.Add("Shift");
        if ((Modifiers & ModWin) != 0) parts.Add("Win");
        parts.Add(KeyName(Key));
        return string.Join(" + ", parts);
    }

    public static string KeyName(int vk)
    {
        if (vk >= 0x30 && vk <= 0x39) return ((char)vk).ToString();
        if (vk >= 0x41 && vk <= 0x5A) return ((char)vk).ToString();
        if (vk >= 0x70 && vk <= 0x87) return "F" + (vk - 0x6F);
        if (vk >= 0x60 && vk <= 0x69) return "Num" + (vk - 0x60);
        return vk switch
        {
            0x08 => "Backspace", 0x09 => "Tab", 0x0D => "Enter", 0x13 => "Pause", 0x1B => "Esc",
            0x20 => "Space", 0x21 => "PageUp", 0x22 => "PageDown", 0x23 => "End", 0x24 => "Home",
            0x25 => "←", 0x26 => "↑", 0x27 => "→", 0x28 => "↓", 0x2C => "PrintScreen", 0x2D => "Insert", 0x2E => "Delete",
            0x6A => "Num*", 0x6B => "Num+", 0x6D => "Num-", 0x6E => "Num.", 0x6F => "Num/",
            0xBA => ";", 0xBB => "=", 0xBC => ",", 0xBD => "-", 0xBE => ".", 0xBF => "/", 0xC0 => "`",
            0xDB => "[", 0xDC => "\\", 0xDD => "]", 0xDE => "'",
            _ => $"VK{vk:X2}",
        };
    }

    /// <summary>Клавиши, которые обычно используются визуальными новеллами (переход по тексту, меню, пропуск).</summary>
    private static readonly HashSet<int> VnKeys = new()
    {
        0x0D, 0x20, 0x1B, 0x11, 0x10, 0x12, 0x09, 0x08, 0x21, 0x22, 0x23, 0x24,
        0x25, 0x26, 0x27, 0x28, 0x2E, 0x2D, 0x70, 0x71, 0x72, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7A, 0x7B,
    };

    /// <summary>Предупреждение о возможном конфликте с управлением игрой (или null).</summary>
    public string? GameConflictWarning()
    {
        if (IsEmpty) return null;
        if (Modifiers == 0)
            return VnKeys.Contains(Key)
                ? "Эта клавиша обычно используется в визуальных новеллах — игра перестанет её получать."
                : "Сочетание без модификаторов (Ctrl/Alt/Shift) может конфликтовать с управлением игрой.";
        if (Modifiers == ModShift || Modifiers == ModCtrl)
            if (VnKeys.Contains(Key) || (Key >= 0x41 && Key <= 0x5A))
                return "Ctrl/Shift + клавиша часто используется играми (пропуск текста, сохранение). Рекомендуется Ctrl+Alt.";
        if (Modifiers == ModAlt && Key == 0x73) return "Alt+F4 закрывает окна — не используйте его.";
        if (Modifiers == ModAlt && Key == 0x0D) return "Alt+Enter обычно переключает полноэкранный режим игры.";
        return null;
    }
}

public sealed class HotkeySet
{
    public Hotkey ToggleUpscale { get; set; } = new() { Modifiers = Hotkey.ModCtrl | Hotkey.ModAlt, Key = 0x55 }; // Ctrl+Alt+U
    public Hotkey ToggleOverlay { get; set; } = new() { Modifiers = Hotkey.ModCtrl | Hotkey.ModAlt, Key = 0x4F }; // Ctrl+Alt+O
    public Hotkey MinimizeGame { get; set; } = new() { Modifiers = Hotkey.ModCtrl | Hotkey.ModAlt, Key = 0x4D };  // Ctrl+Alt+M
    public Hotkey RestoreGame { get; set; } = new() { Modifiers = Hotkey.ModCtrl | Hotkey.ModAlt, Key = 0x47 };   // Ctrl+Alt+G
    public Hotkey Screenshot { get; set; } = new() { Modifiers = Hotkey.ModCtrl | Hotkey.ModAlt, Key = 0x53 };    // Ctrl+Alt+S

    public Hotkey Get(HotkeyAction a) => a switch
    {
        HotkeyAction.ToggleUpscale => ToggleUpscale,
        HotkeyAction.ToggleOverlay => ToggleOverlay,
        HotkeyAction.MinimizeGame => MinimizeGame,
        HotkeyAction.RestoreGame => RestoreGame,
        HotkeyAction.Screenshot => Screenshot,
        _ => throw new ArgumentOutOfRangeException(nameof(a)),
    };

    public void Set(HotkeyAction a, Hotkey h)
    {
        switch (a)
        {
            case HotkeyAction.ToggleUpscale: ToggleUpscale = h; break;
            case HotkeyAction.ToggleOverlay: ToggleOverlay = h; break;
            case HotkeyAction.MinimizeGame: MinimizeGame = h; break;
            case HotkeyAction.RestoreGame: RestoreGame = h; break;
            case HotkeyAction.Screenshot: Screenshot = h; break;
        }
    }

    public HotkeySet Clone()
    {
        var c = new HotkeySet();
        foreach (var a in Enum.GetValues<HotkeyAction>()) c.Set(a, Get(a).Clone());
        return c;
    }

    public static string ActionName(HotkeyAction a) => a switch
    {
        HotkeyAction.ToggleUpscale => "Включить/выключить масштабирование",
        HotkeyAction.ToggleOverlay => "Показать/скрыть оверлей",
        HotkeyAction.MinimizeGame => "Свернуть игру",
        HotkeyAction.RestoreGame => "Вернуть игру",
        HotkeyAction.Screenshot => "Сделать скриншот",
        _ => a.ToString(),
    };

    /// <summary>Список конфликтов внутри набора (одинаковые сочетания для разных действий).</summary>
    public List<string> InternalConflicts()
    {
        var res = new List<string>();
        var acts = Enum.GetValues<HotkeyAction>();
        for (int i = 0; i < acts.Length; i++)
        for (int j = i + 1; j < acts.Length; j++)
        {
            var a = Get(acts[i]); var b = Get(acts[j]);
            if (a.Enabled && b.Enabled && a.SameCombination(b))
                res.Add($"«{ActionName(acts[i])}» и «{ActionName(acts[j])}» используют одно сочетание {a}.");
        }
        return res;
    }
}
