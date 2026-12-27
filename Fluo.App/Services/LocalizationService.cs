using System.Text.RegularExpressions;

namespace Fluo.App.Services;

public sealed record LanguageOption(string Code, string Name);

/// <summary>
/// Локализация интерфейса Fluo: Русский (ru), English (en), Українська (uk), 日本語 (ja).
/// Перевод применяется мгновенно ко всем открытым окнам без перезапуска приложения.
/// </summary>
public static class LocalizationService
{
    public static readonly IReadOnlyList<LanguageOption> Languages = new[]
    {
        new LanguageOption("ru", "Русский"),
        new LanguageOption("en", "English"),
        new LanguageOption("uk", "Українська"),
        new LanguageOption("ja", "日本語"),
    };

    public static string CurrentLanguage { get; private set; } = "ru";
    public static event Action? LanguageChanged;

    public static void SetLanguage(string? code)
    {
        var norm = Normalize(code);
        if (CurrentLanguage == norm) return;
        CurrentLanguage = norm;
        LanguageChanged?.Invoke();
    }

    public static string Normalize(string? code) => code?.Trim().ToLowerInvariant() switch
    {
        "en" => "en",
        "uk" => "uk",
        "ja" => "ja",
        _ => "ru",
    };

    /// <summary>Перевести строку интерфейса (возвращает исходную строку, если выбран русский или перевод не нужен).</summary>
    public static string Tr(string? ruText) => TryTranslate(ruText, out var res) ? res : (ruText ?? "");

    /// <summary>Пытается перевести известную строку интерфейса; возвращает false для пользовательских данных (названий игр, путей и т.п.).</summary>
    public static bool TryTranslate(string? ruText, out string translated)
    {
        translated = ruText ?? "";
        if (CurrentLanguage == "ru" || string.IsNullOrWhiteSpace(ruText)) return false;

        var dict = CurrentLanguage switch
        {
            "en" => En,
            "uk" => Uk,
            "ja" => Ja,
            _ => null,
        };
        if (dict == null) return false;

        var trimmed = ruText.Trim();
        if (dict.TryGetValue(trimmed, out var exact))
        {
            translated = PreservePadding(ruText, exact);
            return true;
        }

        // Проверка регистронезависимого совпадения (для заголовков ВЕРХНИМ РЕГИСТРОМ вроде «ВРЕМЯ В ИГРЕ»)
        if (dict.TryGetValue(trimmed.ToLowerInvariant(), out var lowerMatch))
        {
            var cased = IsAllUpper(trimmed) && CurrentLanguage != "ja" ? lowerMatch.ToUpperInvariant() : lowerMatch;
            translated = PreservePadding(ruText, cased);
            return true;
        }

        // Шаблоны с динамическими числами
        if (TryTranslatePattern(trimmed, CurrentLanguage, out var pat))
        {
            translated = PreservePadding(ruText, pat);
            return true;
        }

        return false;
    }

    private static string PreservePadding(string orig, string repl)
    {
        int lead = 0;
        while (lead < orig.Length && char.IsWhiteSpace(orig[lead])) lead++;
        int trail = 0;
        while (trail < orig.Length - lead && char.IsWhiteSpace(orig[orig.Length - 1 - trail])) trail++;
        if (lead == 0 && trail == 0) return repl;
        return orig[..lead] + repl + orig[(orig.Length - trail)..];
    }

    private static bool IsAllUpper(string s)
    {
        bool hasLetter = false;
        foreach (var ch in s)
        {
            if (!char.IsLetter(ch)) continue;
            hasLetter = true;
            if (!char.IsUpper(ch)) return false;
        }
        return hasLetter;
    }

    private static readonly Regex RxUpdated = new(@"^Обновлено\s+(.+)$", RegexOptions.Compiled);
    private static readonly Regex RxTopN = new(@"^топ-(\d+)\s*·\s*(.+)$", RegexOptions.Compiled);
    private static readonly Regex RxHoursShort = new(@"^(\d+(?:[.,]\d+)?)\s*ч$", RegexOptions.Compiled);
    private static readonly Regex RxMinShort = new(@"^(\d+)\s*мин$", RegexOptions.Compiled);
    private static readonly Regex RxHoursMin = new(@"^(\d+)\s*ч\s*(\d+)\s*мин$", RegexOptions.Compiled);
    private static readonly Regex RxStatusBar = new(@"^(\d+)\s+(?:игра|игры|игр)\s*·\s*([0-9.,]+)\s*ч в играх(\s*·\s*portable)?$", RegexOptions.Compiled);
    private static readonly Regex RxLotteryPicked = new(@"^Выпала новелла:\s*(.+)$", RegexOptions.Compiled);
    private static readonly Regex RxPctLib = new(@"^(\d+%)\s+библиотеки$", RegexOptions.Compiled);
    private static readonly Regex RxOutOf = new(@"^из\s+(\d+)\s*·\s*(\d+%)$", RegexOptions.Compiled);
    private static readonly Regex RxByRatings = new(@"^по\s+(\d+)\s+оценк\w+$", RegexOptions.Compiled);
    private static readonly Regex RxLastMonths = new(@"^последние\s+(\d+)\s+месяц\w*\s*·\s*по дате начала сессии\s*·\s*(в часах|в минутах)$", RegexOptions.Compiled);
    private static readonly Regex RxReadingStatus = new(@"^Буфер обмена:\s*активен(.*)$", RegexOptions.Compiled);
    private static readonly Regex RxChars = new(@"^([\d\s\u00A0]+)\s*симв\.(?:\s*·\s*([\d\s\u00A0]+)\s*симв/ч)?$", RegexOptions.Compiled);

    private static bool TryTranslatePattern(string s, string lang, out string result)
    {
        result = s;
        Match m;

        if ((m = RxStatusBar.Match(s)).Success)
        {
            var cnt = m.Groups[1].Value;
            var hrs = m.Groups[2].Value;
            var port = m.Groups[3].Success ? " · portable" : "";
            result = lang switch
            {
                "en" => $"{cnt} games · {hrs} h played{port}",
                "uk" => $"{cnt} ігор · {hrs} год у іграх{port}",
                "ja" => $"{cnt} 作品 · {hrs} 時間プレイ{port}",
                _ => s,
            };
            return true;
        }
        if ((m = RxUpdated.Match(s)).Success)
        {
            result = lang switch
            {
                "en" => "Updated " + m.Groups[1].Value,
                "uk" => "Оновлено " + m.Groups[1].Value,
                "ja" => "更新 " + m.Groups[1].Value,
                _ => s,
            };
            return true;
        }
        if ((m = RxHoursMin.Match(s)).Success)
        {
            result = lang switch
            {
                "en" => $"{m.Groups[1].Value}h {m.Groups[2].Value}m",
                "uk" => $"{m.Groups[1].Value} год {m.Groups[2].Value} хв",
                "ja" => $"{m.Groups[1].Value}時間{m.Groups[2].Value}分",
                _ => s,
            };
            return true;
        }
        if ((m = RxHoursShort.Match(s)).Success)
        {
            result = lang switch
            {
                "en" => $"{m.Groups[1].Value} h",
                "uk" => $"{m.Groups[1].Value} год",
                "ja" => $"{m.Groups[1].Value}時間",
                _ => s,
            };
            return true;
        }
        if ((m = RxMinShort.Match(s)).Success)
        {
            result = lang switch
            {
                "en" => $"{m.Groups[1].Value} min",
                "uk" => $"{m.Groups[1].Value} хв",
                "ja" => $"{m.Groups[1].Value}分",
                _ => s,
            };
            return true;
        }
        if ((m = RxLotteryPicked.Match(s)).Success)
        {
            result = lang switch
            {
                "en" => $"Picked VN: {m.Groups[1].Value}",
                "uk" => $"Випала новела: {m.Groups[1].Value}",
                "ja" => $"選ばれた作品: {m.Groups[1].Value}",
                _ => s,
            };
            return true;
        }
        if ((m = RxPctLib.Match(s)).Success)
        {
            result = lang switch
            {
                "en" => $"{m.Groups[1].Value} of library",
                "uk" => $"{m.Groups[1].Value} бібліотеки",
                "ja" => $"ライブラリの {m.Groups[1].Value}",
                _ => s,
            };
            return true;
        }
        if ((m = RxOutOf.Match(s)).Success)
        {
            result = lang switch
            {
                "en" => $"of {m.Groups[1].Value} · {m.Groups[2].Value}",
                "uk" => $"з {m.Groups[1].Value} · {m.Groups[2].Value}",
                "ja" => $"{m.Groups[1].Value}中 · {m.Groups[2].Value}",
                _ => s,
            };
            return true;
        }
        if ((m = RxByRatings.Match(s)).Success)
        {
            result = lang switch
            {
                "en" => $"across {m.Groups[1].Value} ratings",
                "uk" => $"за {m.Groups[1].Value} оцінками",
                "ja" => $"{m.Groups[1].Value}件の評価",
                _ => s,
            };
            return true;
        }
        if ((m = RxTopN.Match(s)).Success)
        {
            var n = m.Groups[1].Value;
            var tail = m.Groups[2].Value;
            var tTail = TryTranslate(tail, out var tr) ? tr : tail;
            result = lang switch
            {
                "en" => $"top {n} · {tTail}",
                "uk" => $"топ-{n} · {tTail}",
                "ja" => $"トップ{n} · {tTail}",
                _ => s,
            };
            return true;
        }
        if ((m = RxLastMonths.Match(s)).Success)
        {
            var n = m.Groups[1].Value;
            bool mins = m.Groups[2].Value == "в минутах";
            result = lang switch
            {
                "en" => $"last {n} months · by session start · {(mins ? "in minutes" : "in hours")}",
                "uk" => $"останні {n} міс. · за датою початку сесії · {(mins ? "у хвилинах" : "у годинах")}",
                "ja" => $"過去{n}か月 · セッション開始日別 · {(mins ? "分" : "時間")}",
                _ => s,
            };
            return true;
        }
        if ((m = RxChars.Match(s)).Success)
        {
            var c = m.Groups[1].Value.Trim();
            var spd = m.Groups[2].Success ? m.Groups[2].Value.Trim() : null;
            result = lang switch
            {
                "en" => spd != null ? $"{c} chars · {spd} ch/h" : $"{c} chars",
                "uk" => spd != null ? $"{c} симв. · {spd} симв/год" : $"{c} симв.",
                "ja" => spd != null ? $"{c} 文字 · {spd} 文字/時" : $"{c} 文字",
                _ => s,
            };
            return true;
        }
        if ((m = RxReadingStatus.Match(s)).Success)
        {
            var rest = m.Groups[1].Value
                .Replace("WS-сервер", lang == "en" ? "WS server" : lang == "ja" ? "WSサーバー" : "WS-сервер")
                .Replace("WS-клиент", lang == "en" ? "WS client" : lang == "ja" ? "WSクライアント" : "WS-клієнт")
                .Replace("ожидание", lang == "en" ? "waiting" : lang == "ja" ? "待機中" : "очікування")
                .Replace("подключено", lang == "en" ? "connected" : lang == "ja" ? "接続済み" : "підключено")
                .Replace("подключён", lang == "en" ? "connected" : lang == "ja" ? "接続済み" : "підключено");
            result = lang switch
            {
                "en" => "Clipboard: active" + rest,
                "uk" => "Буфер обміну: активний" + rest,
                "ja" => "クリップボード: 有効" + rest,
                _ => s,
            };
            return true;
        }
        return false;
    }

    // ==================== Словари переводов (ru -> en / uk / ja) ====================
    private static Dictionary<string, string> Build(params (string ru, string tr)[] pairs)
    {
        var d = new Dictionary<string, string>(StringComparer.Ordinal);
        foreach (var (ru, tr) in pairs)
        {
            d[ru] = tr;
            d.TryAdd(ru.ToLowerInvariant(), tr);
        }
        return d;
    }

    private static readonly Dictionary<string, string> En = Build(
        // Top bar & navigation
        ("Библиотека", "Library"),
        ("Статистика", "Statistics"),
        ("Лотерея", "Lottery"),
        ("Лотерея — случайная игра из библиотеки", "Lottery — pick a random game from library"),
        ("Назад", "Back"),
        ("Назад (кнопка мыши «Назад»)", "Back (Mouse Back button)"),
        ("Вперёд", "Forward"),
        ("Вперёд (кнопка мыши «Вперёд»)", "Forward (Mouse Forward button)"),
        ("Поиск по библиотеке", "Search library"),
        ("Добавить игру или директорию", "Add game or folder"),
        ("Обновить библиотеку (сканировать директории)", "Refresh library (scan folders)"),
        ("Настройки", "Settings"),
        ("Изменения сохраняются автоматически", "Changes are saved automatically"),

        // Sidebar
        ("Категории", "Categories"),
        ("Все игры", "All Games"),
        ("Избранное", "Favorites"),
        ("Недавно запущенные", "Recently Played"),
        ("Недавно добавленные", "Recently Added"),
        ("Не начатые", "Not Started"),
        ("Прохожу", "Playing"),
        ("Приостановленные", "Paused"),
        ("Пройденные", "Completed"),
        ("Отложенные", "Postponed"),
        ("Брошенные", "Dropped"),
        ("Требуют проверки VNDB", "Needs VNDB Review"),
        ("Папка не найдена", "Missing Folder"),
        ("Коллекции", "Collections"),
        ("Создайте коллекцию кнопкой «+» и добавляйте в неё игры через контекстное меню карточки.", "Create a collection with \"+\" and add games from a card's context menu."),
        ("Добавить папку с игрой…", "Add game folder…"),
        ("Добавить директорию для сканирования…", "Add scan directory…"),
        ("Сканировать директории сейчас", "Scan directories now"),
        ("Скрыть категорию", "Hide category"),
        ("Показывать, даже если пусто", "Show even when empty"),
        ("Настроить категории…", "Configure categories…"),
        ("Автоматически: скрывать пустые категории", "Auto: hide empty categories"),

        // Library controls & sorting
        ("Фильтры", "Filters"),
        ("По алфавиту", "Alphabetical"),
        ("По времени в игре", "By playtime"),
        ("По дате последнего запуска", "By last played"),
        ("По дате добавления", "By date added"),
        ("По оценке VNDB", "By VNDB rating"),
        ("По моей оценке", "By my rating"),
        ("По году выхода", "By release year"),
        ("Сбросить", "Reset"),
        ("Сбросить фильтры", "Reset filters"),
        ("Жанры", "Genres"),
        ("Теги VNDB", "VNDB Tags"),
        ("Поиск жанров", "Search genres"),
        ("Поиск тегов", "Search tags"),
        ("Разработчик", "Developer"),
        ("Статус", "Status"),

        // Game statuses
        ("Не начата", "Not Started"),
        ("Приостановлена", "Paused"),
        ("Пройдена", "Completed"),
        ("Отложена", "Postponed"),
        ("Брошена", "Dropped"),

        // Game Detail page
        ("Играть", "Play"),
        ("Запущена", "Running"),
        ("Перейти к игре", "Focus game"),
        ("Оверлей", "Overlay"),
        ("Закрыть игру", "Close game"),
        ("Релиз VNDB…", "VNDB Release…"),
        ("Загрузка релизов…", "Loading releases…"),
        ("Переводчик…", "Translator…"),
        ("Определить игру", "Identify game"),
        ("Открыть папку игры", "Open game folder"),
        ("Ещё", "More"),
        ("ВРЕМЯ В ИГРЕ", "PLAYTIME"),
        ("ПОСЛЕДНИЙ ЗАПУСК", "LAST PLAYED"),
        ("ПОСЛЕДНЯЯ СЕССИЯ", "LAST SESSION"),
        ("ПРОЧИТАНО", "CHARS READ"),
        ("СКОРОСТЬ ЧТЕНИЯ", "READING SPEED"),
        ("РЕЙТИНГ VNDB", "VNDB RATING"),
        ("СТАТУС", "STATUS"),
        ("МОЯ ОЦЕНКА ·", "MY RATING ·"),
        ("Нет оценки", "Not rated"),
        ("Аккаунт VNDB не подключён — данные хранятся только локально", "VNDB account not connected — data stored locally"),
        ("Подключить аккаунт", "Connect account"),
        ("Синхронизировать", "Sync"),
        ("Подробности…", "Details…"),
        ("Описание", "Description"),
        ("Информация", "Information"),
        ("Персонажи", "Characters"),
        ("Скриншоты", "Screenshots"),
        ("История сессий", "Session History"),
        ("Настройки запуска", "Launch Settings"),
        ("Мой отзыв", "My Review"),
        ("Короткая заметка для себя — хранится только локально.", "Short personal note — stored locally only."),
        ("Сохранить", "Save"),
        ("Перевести", "Translate"),
        ("Показать оригинал", "Show original"),
        ("Оригинал", "Original"),
        ("Перевод…", "Translating…"),
        ("Показать спойлеры", "Show spoilers"),
        ("Обновить", "Refresh"),
        ("Главный герой", "Protagonist"),
        ("Главный персонаж", "Main character"),
        ("Второстепенный", "Side character"),
        ("Эпизодический", "Makes an appearance"),
        ("Псевдонимы", "Aliases"),
        ("Возраст", "Age"),
        ("Параметры", "Measurements"),
        ("День рождения", "Birthday"),
        ("Волосы", "Hair"),
        ("Глаза", "Eyes"),
        ("Телосложение", "Body"),
        ("Одежда", "Clothes"),
        ("Предметы", "Items"),
        ("Характер", "Personality"),
        ("Роль", "Role"),
        ("Занятия", "Engages in"),
        ("Связано с", "Subject of"),
        ("Озвучка", "Voiced by"),
        ("Сделать скриншот", "Take screenshot"),
        ("Импорт…", "Import…"),
        ("Открыть папку", "Open folder"),
        ("Сначала новые", "Newest first"),
        ("Сначала старые", "Oldest first"),
        ("Скриншотов пока нет", "No screenshots yet"),
        ("Игровых сессий пока не было. Время учитывается автоматически, пока игра запущена.", "No play sessions yet. Playtime is tracked automatically while a game is running."),
        ("Данные о персонажах с VNDB. Щелчок по имени открывает страницу персонажа на vndb.org.", "Character data from VNDB. Click a name to open their page on vndb.org."),

        // Stats page
        ("Настроить", "Configure"),
        ("По реальным данным вашей библиотеки · скрытые игры не учитываются", "Based on your local library data · hidden games excluded"),
        ("По реальным данным вашей библиотеки, включая скрытые игры", "Based on your local library data, including hidden games"),
        ("Визуальных новелл", "Visual Novels"),
        ("в библиотеке", "in library"),
        ("Всего в играх", "Total Playtime"),
        ("Запускались", "Played"),
        ("Пройдено", "Completed"),
        ("Игровых сессий", "Play Sessions"),
        ("записано", "recorded"),
        ("Средняя сессия", "Avg. Session"),
        ("продолжительность", "duration"),
        ("В среднем на игру", "Avg. per Game"),
        ("среди запускавшихся", "among played"),
        ("Средняя оценка", "Avg. Rating"),
        ("Связано с VNDB", "Linked to VNDB"),
        ("Скриншотов", "Screenshots"),
        ("в галереях игр", "in game galleries"),
        ("Место на диске", "Disk Space"),
        ("Скриншоты на диске", "Screenshots Size"),
        ("хранилище Fluo", "Fluo storage"),
        ("Прочитано символов", "Characters Read"),
        ("Скорость чтения", "Reading Speed"),
        ("средняя по сессиям с текстом", "avg. across text sessions"),
        ("Часы по месяцам", "Hours by Month"),
        ("Популярные жанры", "Top Genres"),
        ("Часы по жанрам", "Hours by Genre"),
        ("по числу игр", "by game count"),
        ("по времени игры", "by playtime"),
        ("Статусы прохождения", "Completion Status"),
        ("Часы по дням недели", "Hours by Weekday"),
        ("за всё время · в часах", "all time · in hours"),
        ("Топ по времени в игре", "Most Played"),
        ("Популярные теги", "Top Tags"),
        ("По разработчикам", "Top Developers"),
        ("По годам выхода", "By Release Year"),
        ("Распределение оценок", "Rating Distribution"),
        ("всего", "total"),
        ("Пн", "Mon"), ("Вт", "Tue"), ("Ср", "Wed"), ("Чт", "Thu"), ("Пт", "Fri"), ("Сб", "Sat"), ("Вс", "Sun"),

        // Settings sections & rows
        ("Внешний вид", "Appearance"),
        ("Тема оформления, обложки и отображение содержимого", "Theme, language, covers, and display options"),
        ("Язык интерфейса", "Interface language"),
        ("Выбор языка интерфейса Fluo. Применяется сразу без перезапуска.", "Choose the Fluo UI language. Applies immediately without restart."),
        ("Тема", "Theme"),
        ("Фарфор", "Porcelain"), ("Бриз", "Breeze"), ("Полночь", "Midnight"), ("Графит", "Graphite"),
        ("Лён", "Linen"), ("Сирень", "Lilac"), ("Ирис", "Iris"), ("Шалфей", "Sage"),
        ("Пион", "Peony"), ("Хвоя", "Forest"), ("Лагуна", "Lagoon"),
        ("Системный (Segoe UI)", "System (Segoe UI)"),
        ("Google Sans (бета)", "Google Sans (beta)"),
        ("Слова («Библиотека» и «Статистика»)", "Labels (\"Library\" & \"Statistics\")"),
        ("Компактные кнопки-иконки", "Compact icon buttons"),
        ("Плавные анимации", "Smooth animations"),
        ("Переходы между разделами, наведение на обложки и отклик кнопок.", "Page transitions, cover hover effects, and button feedback."),
        ("Шрифт интерфейса (бета)", "Interface font (beta)"),
        ("Меняет системный шрифт во всей программе и подстраивает начертания заголовков, кнопок и описаний.", "Changes the font across the app and adjusts heading, button, and text weights."),
        ("Кнопки «Библиотека» и «Статистика»", "Top navigation buttons"),
        ("Отображение разделов в верхней панели: словами (как по умолчанию) или компактными иконками, как «Настройки» и «Добавить».", "Show top navigation as labels (default) or compact icons."),
        ("Раздельные окна в панели фильтров (бета)", "Split filter panels (beta)"),
        ("Отображать «Жанры», «Теги VNDB» и параметры фильтрации как три отдельные карточки вместо одной общей панели.", "Display Genres, VNDB Tags, and filter controls as three separate cards."),
        ("Размер обложек", "Cover size"),
        ("Ширина карточки игры в сетке библиотеки. Тот же ползунок есть на панели библиотеки.", "Card width in the library grid."),
        ("Размывать откровенные обложки", "Blur NSFW covers"),
        ("Обложки, отмеченные в VNDB как откровенные, показываются размытыми (кроме обложек, выбранных вами).", "Covers flagged as explicit on VNDB are blurred (unless manually set)."),
        ("Показывать скрытые игры", "Show hidden games"),
        ("Игры, скрытые через контекстное меню, снова появятся в библиотеке и счётчиках.", "Games hidden via context menu reappear in the library and counters."),
        ("Скрывать теги-спойлеры", "Hide spoiler tags"),
        ("Теги VNDB, раскрывающие сюжет, по умолчанию скрыты на странице игры.", "Plot-revealing VNDB tags are hidden by default on game pages."),
        ("Показывать теги откровенного содержания", "Show explicit tags"),
        ("Теги категории «эротика» на странице игры и в фильтрах библиотеки.", "Show sexual content tags on game pages and in library filters."),
        ("Аккаунт VNDB", "VNDB Account"),
        ("Перевод описаний", "Translation"),
        ("Запуск игр", "Game Launch"),
        ("Учёт времени", "Time Tracking"),
        ("Учёт времени и чтение", "Time & Reading Tracking"),
        ("Классический учёт и встроенное отслеживание чтения (аналог ExStatic)", "Classic tracking and built-in reading tracker (ExStatic-style)"),
        ("Режим отслеживания времени", "Playtime tracking mode"),
        ("Классическое отслеживание (процесс и ввод)", "Classic tracking (process & input)"),
        ("Отслеживание чтения — встроенный ExStatic (по потоку текста)", "Reading tracking — built-in ExStatic (by text stream)"),
        ("Учитывать время только когда окно игры активно", "Count time only when game window is active"),
        ("Останавливать учёт при простое", "Pause tracking when idle"),
        ("Минимальная длительность сессии", "Minimum session length"),
        ("Ожидание перезапуска процесса", "Process restart grace period"),
        ("ВСТРОЕННОЕ ОТСЛЕЖИВАНИЕ ЧТЕНИЯ (EXSTATIC)", "BUILT-IN READING TRACKER (EXSTATIC)"),
        ("Пауза чтения без нового текста", "Reading pause timeout (no new text)"),
        ("Считать символы и в классическом режиме", "Count characters in classic mode too"),
        ("Перехват текста из буфера обмена", "Monitor clipboard text"),
        ("Исключать пробелы и знаки препинания", "Exclude spaces and punctuation"),
        ("Встроенный WebSocket-сервер (совместим с ExStatic)", "Built-in WebSocket server (ExStatic compatible)"),
        ("Подключаться к WebSocket (Textractor / Agent / Luna)", "Connect to WebSocket (Textractor / Agent / Luna)"),
        ("Интеграция с Discord", "Discord Integration"),
        ("Расширенное отображение статуса (Discord Rich Presence)", "Discord Rich Presence status integration"),
        ("Включить Discord Rich Presence", "Enable Discord Rich Presence"),
        ("Статус подключения", "Connection status"),
        ("Выключено", "Disabled"),
        ("Переподключить", "Reconnect"),
        ("Когда показывать статус", "When to show status"),
        ("Только во время игры", "Only while playing"),
        ("Всегда (в библиотеке и во время игры)", "Always (in library and while playing)"),
        ("Показывать название новеллы", "Show visual novel title"),
        ("Показывать обложку с VNDB", "Show VNDB cover art"),
        ("Кнопка «Открыть в VNDB»", "\"Open on VNDB\" button"),
        ("Показывать прочитанные символы и скорость", "Show characters read & speed"),
        ("Конфиденциальность для 18+ / NSFW", "18+ / NSFW privacy mode"),
        ("Свой Discord Application ID (необязательно)", "Custom Discord Application ID (optional)"),
        ("По умолчанию используется встроенное приложение Fluo — ничего вводить не нужно. Поле нужно только если вы хотите подключить своё приложение из Discord Developer Portal.", "Uses the built-in Fluo Discord app by default — no setup needed. Only enter an ID if you want to use your own Discord Developer Portal app."),
        ("Укажите Discord Application ID в настройках ниже", "Enter a Discord Application ID in settings below"),
        ("Discord не запущен", "Discord is not running"),
        ("Скриншоты и изображения", "Screenshots & Images"),
        ("Горячие клавиши", "Hotkeys"),
        ("Резервное копирование", "Backups"),
        ("Данные и о программе", "Data & About"),
        ("Добавить директорию", "Add directory"),
        ("Добавить исключение", "Add exclusion"),
        ("Сканировать при запуске", "Scan on startup"),
        ("Визуальные новеллы из Steam", "Steam visual novels"),
        ("Сканировать сейчас", "Scan now"),
        ("Сканировать", "Scan"),
        ("Отмена", "Cancel"),
        ("Удалить", "Delete"),
        ("Закрыть", "Close"),
        ("Открыть", "Open"),
        ("Показать в папке", "Show in folder"),
        ("Копировать в буфер обмена", "Copy to clipboard"),
        ("Сделать баннером игры", "Set as game banner"),
        ("Нет данных", "No data")
    );

    private static readonly Dictionary<string, string> Uk = Build(
        ("Библиотека", "Бібліотека"),
        ("Статистика", "Статистика"),
        ("Лотерея", "Лотерея"),
        ("Лотерея — случайная игра из библиотеки", "Лотерея — випадкова гра з бібліотеки"),
        ("Назад", "Назад"),
        ("Назад (кнопка мыши «Назад»)", "Назад (кнопка миші «Назад»)"),
        ("Вперёд", "Вперед"),
        ("Вперёд (кнопка мыши «Вперёд»)", "Вперед (кнопка миші «Вперед»)"),
        ("Поиск по библиотеке", "Пошук у бібліотеці"),
        ("Добавить игру или директорию", "Додати гру або теку"),
        ("Обновить библиотеку (сканировать директории)", "Оновити бібліотеку (сканувати теки)"),
        ("Настройки", "Налаштування"),
        ("Изменения сохраняются автоматически", "Зміни зберігаються автоматично"),

        ("Категории", "Категорії"),
        ("Все игры", "Усі ігри"),
        ("Избранное", "Обране"),
        ("Недавно запущенные", "Нещодавно запущені"),
        ("Недавно добавленные", "Нещодавно додані"),
        ("Не начатые", "Не розпочаті"),
        ("Прохожу", "Проходжу"),
        ("Приостановленные", "Призупинені"),
        ("Пройденные", "Пройдені"),
        ("Отложенные", "Відкладені"),
        ("Брошенные", "Покинуті"),
        ("Требуют проверки VNDB", "Потребують перевірки VNDB"),
        ("Папка не найдена", "Теку не знайдено"),
        ("Коллекции", "Колекції"),
        ("Создайте коллекцию кнопкой «+» и добавляйте в неё игры через контекстное меню карточки.", "Створіть колекцію кнопкою «+» і додавайте ігри через контекстне меню картки."),

        ("Фильтры", "Фільтри"),
        ("По алфавиту", "За алфавітом"),
        ("По времени в игре", "За часом у грі"),
        ("По дате последнего запуска", "За датою останнього запуску"),
        ("По дате добавления", "За датою додавання"),
        ("По оценке VNDB", "За оцінкою VNDB"),
        ("По моей оценке", "За моєю оцінкою"),
        ("По году выхода", "За роком виходу"),
        ("Сбросить", "Скинути"),
        ("Жанры", "Жанри"),
        ("Теги VNDB", "Теги VNDB"),
        ("Статус", "Статус"),

        ("Не начата", "Не розпочата"),
        ("Приостановлена", "Призупинена"),
        ("Пройдена", "Пройдена"),
        ("Отложена", "Відкладена"),
        ("Брошена", "Покинута"),

        ("Играть", "Грати"),
        ("Запущена", "Запущена"),
        ("Перейти к игре", "Перейти до гри"),
        ("Оверлей", "Оверлей"),
        ("Закрыть игру", "Закрити гру"),
        ("Релиз VNDB…", "Реліз VNDB…"),
        ("Переводчик…", "Перекладач…"),
        ("Определить игру", "Визначити гру"),
        ("Открыть папку игры", "Відкрити теку гри"),
        ("Ещё", "Ще"),
        ("ВРЕМЯ В ИГРЕ", "ЧАС У ГРІ"),
        ("ПОСЛЕДНИЙ ЗАПУСК", "ОСТАННІЙ ЗАПУСК"),
        ("ПОСЛЕДНЯЯ СЕССИЯ", "ОСТАННЯ СЕСІЯ"),
        ("ПРОЧИТАНО", "ПРОЧИТАНО"),
        ("СКОРОСТЬ ЧТЕНИЯ", "ШВИДКІСТЬ ЧИТАННЯ"),
        ("РЕЙТИНГ VNDB", "РЕЙТИНГ VNDB"),
        ("МОЯ ОЦЕНКА ·", "МОЯ ОЦІНКА ·"),
        ("Нет оценки", "Немає оцінки"),
        ("Аккаунт VNDB не подключён — данные хранятся только локально", "Акаунт VNDB не підключено — дані зберігаються лише локально"),
        ("Подключить аккаунт", "Підключити акаунт"),
        ("Описание", "Опис"),
        ("Информация", "Інформація"),
        ("Персонажи", "Персонажі"),
        ("Скриншоты", "Скриншоти"),
        ("История сессий", "Історія сесій"),
        ("Настройки запуска", "Налаштування запуску"),
        ("Мой отзыв", "Мій відгук"),
        ("Сохранить", "Зберегти"),
        ("Перевести", "Перекласти"),
        ("Показать спойлеры", "Показати спойлери"),
        ("Обновить", "Оновити"),
        ("Главный герой", "Головний герой"),
        ("Главный персонаж", "Головний персонаж"),
        ("Второстепенный", "Другорядний"),
        ("Сделать скриншот", "Зробити скриншот"),
        ("Импорт…", "Імпорт…"),
        ("Открыть папку", "Відкрити теку"),

        ("Настроить", "Налаштувати"),
        ("Визуальных новелл", "Візуальних новел"),
        ("в библиотеке", "у бібліотеці"),
        ("Всего в играх", "Усього в іграх"),
        ("Запускались", "Запускалися"),
        ("Пройдено", "Пройдено"),
        ("Игровых сессий", "Ігрових сесій"),
        ("записано", "записано"),
        ("Средняя сессия", "Середня сесія"),
        ("продолжительность", "тривалість"),
        ("В среднем на игру", "У середньому на гру"),
        ("Средняя оценка", "Середня оцінка"),
        ("Связано с VNDB", "Пов'язано з VNDB"),
        ("Скриншотов", "Скриншотів"),
        ("Место на диске", "Місце на диску"),
        ("Скриншоты на диске", "Скриншоти на диску"),
        ("Прочитано символов", "Прочитано символів"),
        ("Скорость чтения", "Швидкість читання"),
        ("Часы по месяцам", "Години за місяцями"),
        ("Популярные жанры", "Популярні жанри"),
        ("Часы по жанрам", "Години за жанрами"),
        ("Статусы прохождения", "Статуси проходження"),
        ("Часы по дням недели", "Години за днями тижня"),

        ("Внешний вид", "Зовнішній вигляд"),
        ("Тема оформления, обложки и отображение содержимого", "Тема оформлення, мова, обкладинки та відображення"),
        ("Язык интерфейса", "Мова інтерфейсу"),
        ("Выбор языка интерфейса Fluo. Применяется сразу без перезапуска.", "Вибір мови інтерфейсу Fluo. Застосовується одразу без перезапуску."),
        ("Тема", "Тема"),
        ("Фарфор", "Порцеляна"), ("Бриз", "Бриз"), ("Полночь", "Північ"), ("Графит", "Графіт"),
        ("Лён", "Льон"), ("Сирень", "Бузок"), ("Ирис", "Ірис"), ("Шалфей", "Шавлія"),
        ("Пион", "Півонія"), ("Хвоя", "Хвоя"), ("Лагуна", "Лагуна"),
        ("Системный (Segoe UI)", "Системний (Segoe UI)"),
        ("Слова («Библиотека» и «Статистика»)", "Слова («Бібліотека» та «Статистика»)"),
        ("Компактные кнопки-иконки", "Компактні кнопки-іконки"),
        ("Плавные анимации", "Плавні анімації"),
        ("Шрифт интерфейса (бета)", "Шрифт інтерфейсу (бета)"),
        ("Кнопки «Библиотека» и «Статистика»", "Кнопки «Бібліотека» та «Статистика»"),
        ("Раздельные окна в панели фильтров (бета)", "Окремі вікна в панелі фільтрів (бета)"),
        ("Размер обложек", "Розмір обкладинок"),
        ("Размывать откровенные обложки", "Розмивати відверті обкладинки"),
        ("Показывать скрытые игры", "Показувати приховані ігри"),
        ("Скрывать теги-спойлеры", "Приховувати теги-спойлери"),
        ("Показывать теги откровенного содержания", "Показувати теги відвертого змісту"),
        ("Аккаунт VNDB", "Акаунт VNDB"),
        ("Перевод описаний", "Переклад описів"),
        ("Запуск игр", "Запуск ігор"),
        ("Учёт времени", "Облік часу"),
        ("Учёт времени и чтение", "Облік часу та читання"),
        ("Режим отслеживания времени", "Режим відстеження часу"),
        ("Классическое отслеживание (процесс и ввод)", "Класичне відстеження (процес і введення)"),
        ("Отслеживание чтения — встроенный ExStatic (по потоку текста)", "Відстеження читання — вбудований ExStatic (за потоком тексту)"),
        ("Интеграция с Discord", "Інтеграція з Discord"),
        ("Включить Discord Rich Presence", "Увімкнути Discord Rich Presence"),
        ("Статус подключения", "Статус підключення"),
        ("Выключено", "Вимкнено"),
        ("Переподключить", "Перепідключити"),
        ("Только во время игры", "Лише під час гри"),
        ("Всегда (в библиотеке и во время игры)", "Завжди (у бібліотеці та під час гри)"),
        ("Горячие клавиши", "Гарячі клавіші"),
        ("Резервное копирование", "Резервне копіювання"),
        ("Данные и о программе", "Дані та про програму"),
        ("Сканировать при запуске", "Сканувати при запуску"),
        ("Визуальные новеллы из Steam", "Візуальні новели зі Steam"),
        ("Отмена", "Скасувати"),
        ("Удалить", "Видалити"),
        ("Закрыть", "Закрити"),
        ("Открыть", "Відкрити")
    );

    private static readonly Dictionary<string, string> Ja = Build(
        ("Библиотека", "ライブラリ"),
        ("Статистика", "統計"),
        ("Лотерея", "ガチャ"),
        ("Лотерея — случайная игра из библиотеки", "ガチャ — ライブラリからランダムに選択"),
        ("Назад", "戻る"),
        ("Назад (кнопка мыши «Назад»)", "戻る（マウスの戻るボタン）"),
        ("Вперёд", "進む"),
        ("Вперёд (кнопка мыши «Вперёд»)", "進む（マウスの進むボタン）"),
        ("Поиск по библиотеке", "ライブラリを検索"),
        ("Добавить игру или директорию", "ゲーム・フォルダを追加"),
        ("Обновить библиотеку (сканировать директории)", "ライブラリを更新（スキャン）"),
        ("Настройки", "設定"),
        ("Изменения сохраняются автоматически", "変更は自動的に保存されます"),

        ("Категории", "カテゴリー"),
        ("Все игры", "すべての作品"),
        ("Избранное", "お気に入り"),
        ("Недавно запущенные", "最近プレイ"),
        ("Недавно добавленные", "最近追加"),
        ("Не начатые", "未プレイ"),
        ("Прохожу", "プレイ中"),
        ("Приостановленные", "中断中"),
        ("Пройденные", "クリア済み"),
        ("Отложенные", "保留"),
        ("Брошенные", "中断・放棄"),
        ("Требуют проверки VNDB", "VNDB確認待ち"),
        ("Папка не найдена", "フォルダ不明"),
        ("Коллекции", "コレクション"),
        ("Создайте коллекцию кнопкой «+» и добавляйте в неё игры через контекстное меню карточки.", "「+」でコレクションを作成し、カードの右クリックメニューから追加できます。"),

        ("Фильтры", "フィルター"),
        ("По алфавиту", "タイトル順"),
        ("По времени в игре", "プレイ時間順"),
        ("По дате последнего запуска", "最終プレイ順"),
        ("По дате добавления", "追加日順"),
        ("По оценке VNDB", "VNDB評価順"),
        ("По моей оценке", "自分の評価順"),
        ("По году выхода", "発売年順"),
        ("Сбросить", "リセット"),
        ("Жанры", "ジャンル"),
        ("Теги VNDB", "VNDBタグ"),
        ("Статус", "ステータス"),

        ("Не начата", "未プレイ"),
        ("Приостановлена", "中断中"),
        ("Пройдена", "クリア済み"),
        ("Отложена", "保留"),
        ("Брошена", "中止"),

        ("Играть", "プレイ"),
        ("Запущена", "実行中"),
        ("Перейти к игре", "ゲーム画面へ"),
        ("Оверлей", "オーバーレイ"),
        ("Закрыть игру", "ゲームを終了"),
        ("Релиз VNDB…", "VNDBリリース…"),
        ("Переводчик…", "翻訳者…"),
        ("Определить игру", "作品を特定"),
        ("Открыть папку игры", "フォルダを開く"),
        ("Ещё", "その他"),
        ("ВРЕМЯ В ИГРЕ", "プレイ時間"),
        ("ПОСЛЕДНИЙ ЗАПУСК", "最終プレイ"),
        ("ПОСЛЕДНЯЯ СЕССИЯ", "前回のセッション"),
        ("ПРОЧИТАНО", "読了文字数"),
        ("СКОРОСТЬ ЧТЕНИЯ", "読書速度"),
        ("РЕЙТИНГ VNDB", "VNDB評価"),
        ("МОЯ ОЦЕНКА ·", "マイ評価 ·"),
        ("Нет оценки", "未評価"),
        ("Аккаунт VNDB не подключён — данные хранятся только локально", "VNDBアカウント未連携 — データはローカルのみ保存"),
        ("Подключить аккаунт", "アカウント連携"),
        ("Описание", "あらすじ"),
        ("Информация", "詳細情報"),
        ("Персонажи", "キャラクター"),
        ("Скриншоты", "スクリーンショット"),
        ("История сессий", "プレイ履歴"),
        ("Настройки запуска", "起動設定"),
        ("Мой отзыв", "メモ・感想"),
        ("Сохранить", "保存"),
        ("Перевести", "翻訳"),
        ("Показать спойлеры", "ネタバレを表示"),
        ("Обновить", "更新"),
        ("Главный герой", "主人公"),
        ("Главный персонаж", "メインキャラ"),
        ("Второстепенный", "サブキャラ"),
        ("Эпизодический", "その他"),
        ("Сделать скриншот", "スクリーンショット撮影"),
        ("Импорт…", "インポート…"),
        ("Открыть папку", "フォルダを開く"),

        ("Настроить", "設定"),
        ("Визуальных новелл", "登録作品数"),
        ("в библиотеке", "ライブラリ内"),
        ("Всего в играх", "総プレイ時間"),
        ("Запускались", "プレイ済み"),
        ("Пройдено", "クリア済み"),
        ("Игровых сессий", "セッション数"),
        ("записано", "記録済み"),
        ("Средняя сессия", "平均セッション"),
        ("продолжительность", "時間"),
        ("В среднем на игру", "作品あたり平均"),
        ("Средняя оценка", "平均評価"),
        ("Связано с VNDB", "VNDB連携済み"),
        ("Скриншотов", "スクリーンショット"),
        ("Место на диске", "ディスク容量"),
        ("Скриншоты на диске", "SS容量"),
        ("Прочитано символов", "総読了文字数"),
        ("Скорость чтения", "平均読書速度"),
        ("Часы по месяцам", "月別プレイ時間"),
        ("Популярные жанры", "人気ジャンル"),
        ("Часы по жанрам", "ジャンル別時間"),
        ("Статусы прохождения", "進行状況"),
        ("Часы по дням недели", "曜日別プレイ時間"),
        ("Пн", "月"), ("Вт", "火"), ("Ср", "水"), ("Чт", "木"), ("Пт", "金"), ("Сб", "土"), ("Вс", "日"),

        ("Внешний вид", "外観"),
        ("Тема оформления, обложки и отображение содержимого", "テーマ、言語、カバー表示の設定"),
        ("Язык интерфейса", "表示言語"),
        ("Выбор языка интерфейса Fluo. Применяется сразу без перезапуска.", "Fluoの表示言語を切り替えます（再起動不要）。"),
        ("Тема", "テーマ"),
        ("Фарфор", "ポーセリン"), ("Бриз", "ブリーズ"), ("Полночь", "ミッドナイト"), ("Графит", "グラファイト"),
        ("Лён", "リネン"), ("Сирень", "ライラック"), ("Ирис", "アイリス"), ("Шалфей", "セージ"),
        ("Пион", "ピオニー"), ("Хвоя", "フォレスト"), ("Лагуна", "ラグーン"),
        ("Системный (Segoe UI)", "システム (Segoe UI)"),
        ("Слова («Библиотека» и «Статистика»)", "ラベル表示（「ライブラリ」「統計」）"),
        ("Компактные кнопки-иконки", "コンパクトアイコン"),
        ("Плавные анимации", "スムーズアニメーション"),
        ("Шрифт интерфейса (бета)", "UIフォント（ベータ）"),
        ("Кнопки «Библиотека» и «Статистика»", "上部ナビゲーション表示"),
        ("Раздельные окна в панели фильтров (бета)", "フィルター分割パネル（ベータ）"),
        ("Размер обложек", "カバーサイズ"),
        ("Размывать откровенные обложки", "NSFWカバーにぼかし"),
        ("Показывать скрытые игры", "非表示の作品を表示"),
        ("Скрывать теги-спойлеры", "ネタバレタグを隠す"),
        ("Показывать теги откровенного содержания", "R18タグを表示"),
        ("Аккаунт VNDB", "VNDBアカウント"),
        ("Перевод описаний", "あらすじ翻訳"),
        ("Запуск игр", "ゲーム起動"),
        ("Учёт времени", "時間・読書計測"),
        ("Учёт времени и чтение", "プレイ時間・読書計測"),
        ("Режим отслеживания времени", "時間計測モード"),
        ("Классическое отслеживание (процесс и ввод)", "クラシック計測（プロセス・入力）"),
        ("Отслеживание чтения — встроенный ExStatic (по потоку текста)", "読書計測 — 内蔵ExStatic（テキスト受信ベース）"),
        ("ВСТРОЕННОЕ ОТСЛЕЖИВАНИЕ ЧТЕНИЯ (EXSTATIC)", "内蔵読書トラッカー（EXSTATIC互換）"),
        ("Интеграция с Discord", "Discord連携"),
        ("Расширенное отображение статуса (Discord Rich Presence)", "Discord Rich Presence ステータス表示"),
        ("Включить Discord Rich Presence", "Discord Rich Presence を有効にする"),
        ("Статус подключения", "接続状態"),
        ("Выключено", "オフ"),
        ("Переподключить", "再接続"),
        ("Только во время игры", "プレイ中のみ"),
        ("Всегда (в библиотеке и во время игры)", "常時（ライブラリ・プレイ中）"),
        ("Горячие клавиши", "ショートカットキー"),
        ("Резервное копирование", "バックアップ"),
        ("Данные и о программе", "データとバージョン情報"),
        ("Сканировать при запуске", "起動時にスキャン"),
        ("Визуальные новеллы из Steam", "Steamのビジュアルノベル"),
        ("Отмена", "キャンセル"),
        ("Удалить", "削除"),
        ("Закрыть", "閉じる"),
        ("Открыть", "開く")
    );
}
