using System.Collections.ObjectModel;
using System.Media;
using System.Text.Json.Nodes;
using System.Windows;
using System.Windows.Threading;
using CommunityToolkit.Mvvm.ComponentModel;
using Fluo.App.Dialogs;
using Fluo.App.Overlay;
using Fluo.Core;
using Fluo.Core.Launch;
using Fluo.Core.Models;
using Fluo.Core.Native;

namespace Fluo.App.Services;

/// <summary>
/// Координатор запущенных игр: запуск, оверлей, масштабирование (через процесс Fluo.Upscaler),
/// горячие клавиши, скриншоты, закрытие игры. Работает в UI-потоке.
/// </summary>
public sealed partial class GameRuntime : ObservableObject
{
    private readonly Dictionary<long, GameRunState> _states = new();
    private readonly Dictionary<long, OverlayWindow> _overlays = new();
    private GameRunState? _upscaleOwner;
    private string? _lastHotkeyFailures;
    private readonly Dispatcher _ui = Application.Current.Dispatcher;

    public ObservableCollection<GameRunState> Running { get; } = new();
    public ObservableCollection<AlgorithmOption> AlgorithmOptions { get; } = new();

    [ObservableProperty] private bool _hasRunning;

    public event Action<Game>? OpenGameRequested;

    public GameRuntime()
    {
        foreach (var a in UpscaleAlgorithms.All)
            AlgorithmOptions.Add(new AlgorithmOption { Id = a.Id, Name = a.Name, Description = a.Description, Available = true });

        var s = AppServices.Sessions;
        s.SessionStarted += x => _ui.BeginInvoke(() => OnSessionStarted(x));
        s.SessionEnded += x => _ui.BeginInvoke(() => OnSessionEnded(x));
        s.WindowChanged += x => _ui.BeginInvoke(() => OnWindowChanged(x));
        s.Ticked += x => _ui.BeginInvoke(() => OnTicked(x));
        AppServices.Upscaler.EventReceived += e => _ui.BeginInvoke(() => OnUpscalerEvent(e));
        AppServices.Upscaler.ProcessExited += r => _ui.BeginInvoke(() => OnUpscalerExited(r));
        AppServices.Hotkeys.Pressed += a => _ui.BeginInvoke(() => OnHotkey(a));
    }

    /// <summary>Проверка реально доступных алгоритмов (компиляция шейдеров на этом GPU).</summary>
    public async Task RefreshAlgorithmsAsync()
    {
        try
        {
            var list = await Fluo.Core.Upscale.UpscalerClient.QueryAlgorithmsAsync();
            if (list.Count == 0) return;
            AlgorithmOptions.Clear();
            foreach (var cat in UpscaleAlgorithms.All)
            {
                var found = list.FirstOrDefault(x => x.Id == cat.Id);
                AlgorithmOptions.Add(new AlgorithmOption
                {
                    Id = cat.Id, Name = cat.Name, Description = cat.Description,
                    Available = found?.Available ?? false,
                });
            }
            foreach (var extra in list.Where(x => UpscaleAlgorithms.All.All(c => c.Id != x.Id)))
                AlgorithmOptions.Add(new AlgorithmOption { Id = extra.Id, Name = extra.Name, Description = extra.Description, Available = extra.Available });
        }
        catch (Exception ex) { Log.Warn("Список алгоритмов: " + ex.Message); }
    }

    public GameRunState? StateOf(long gameId) => _states.TryGetValue(gameId, out var s) ? s : null;

    // ======================= Запуск =======================
    public void Play(Game g)
    {
        if (AppServices.Sessions.IsRunning(g.Id))
        {
            var st = StateOf(g.Id);
            if (st != null) Restore(st);
            return;
        }
        if (g.IsMissing || !System.IO.Directory.Exists(g.FolderPath))
        {
            Dialogs.Dialogs.Error("Папка игры не найдена", $"Папка «{g.FolderPath}» недоступна.\nПодключите диск или укажите новое расположение на странице игры (⋯ → «Указать новое расположение»).");
            return;
        }
        try
        {
            AppServices.Sessions.Launch(g);
            AppServices.Library.NotifyUpdated(g);
            if (AppServices.Settings.Current.MinimizeLauncherOnPlay && Application.Current.MainWindow is { } mw)
                mw.WindowState = WindowState.Minimized;
        }
        catch (GameLaunchException ex)
        {
            Dialogs.Dialogs.Error("Не удалось запустить игру", ex.Message);
        }
    }

    private void OnSessionStarted(GameSession s)
    {
        var profile = AppServices.Profiles.ForGame(s.Game);
        var st = new GameRunState(s, this, profile);
        _states[s.Game.Id] = st;
        Running.Add(st);
        HasRunning = true;
        ApplyHotkeys();
        if (AppServices.Settings.Current.OverlayEnabled)
        {
            var ov = new OverlayWindow(st);
            _overlays[s.Game.Id] = ov;
            ov.Show();
        }
        AppServices.Library.NotifyUpdated(s.Game);
        if (s.GameWindow != IntPtr.Zero) OnWindowChanged(s);
    }

    private void OnWindowChanged(GameSession s)
    {
        if (!_states.TryGetValue(s.Game.Id, out var st)) return;
        st.HasWindow = s.GameWindow != IntPtr.Zero;
        st.StatusText = st.HasWindow ? null : "Ожидание окна игры…";
        if (_overlays.TryGetValue(s.Game.Id, out var ov)) ov.AttachTo(s.GameWindow);
        Log.Info($"Окно игры «{s.Game.Title}»: {(st.HasWindow ? Win32.GetText(s.GameWindow) + $" (0x{s.GameWindow.ToInt64():X})" : "нет")}");

        if (st == _upscaleOwner && (st.IsUpscaling || st.IsUpscaleStarting))
        {
            // Окно пересоздано (смена режима/перезапуск движка) — перезапускаем масштабирование для нового окна
            if (st.HasWindow) StartUpscale(st, silent: true);
            else StopUpscale(st);
        }
        else if (st.HasWindow && st.Settings.AutoStart && AppServices.Settings.Current.UpscalerEnabled && !st.IsUpscaling)
        {
            var timer = new DispatcherTimer { Interval = TimeSpan.FromSeconds(2) };
            timer.Tick += (_, _) =>
            {
                timer.Stop();
                if (_states.ContainsKey(s.Game.Id) && s.GameWindow != IntPtr.Zero && !st.IsUpscaling) StartUpscale(st, silent: true);
            };
            timer.Start();
        }
    }

    private void OnTicked(GameSession s)
    {
        if (!_states.TryGetValue(s.Game.Id, out var st)) return;
        var baseText = Format.Duration(s.DurationSeconds) + (s.PauseReason != null ? " · пауза: " + s.PauseReason : "");
        if (s.CharsRead > 0)
        {
            var cph = s.CharsPerHour;
            st.ReadingText = cph > 0
                ? $"{s.CharsRead.ToString("N0", Format.Ru)} симв. · {cph.ToString("N0", Format.Ru)} симв/ч"
                : $"{s.CharsRead.ToString("N0", Format.Ru)} симв.";
            st.ElapsedText = baseText + " · " + st.ReadingText;
        }
        else
        {
            st.ReadingText = "";
            st.ElapsedText = baseText;
        }
        // Если окно так и не найдено — предлагаем выбрать вручную (один раз)
        if (!st.HasWindow && s.HasEverHadProcess && (DateTime.UtcNow - s.StartedUtc).TotalSeconds > 25 && st.StatusText != "Окно не найдено")
        {
            st.StatusText = "Окно не найдено";
            AppServices.Toasts.Show("Не удалось определить окно игры", $"«{s.Game.DisplayTitle}» запущена, но её окно не найдено автоматически.",
                ToastKind.Warning, "Выбрать окно", () => PickWindowManually(st), 15);
        }
    }

    private void OnSessionEnded(GameSession s)
    {
        if (!_states.Remove(s.Game.Id, out var st)) return;
        Running.Remove(st);
        HasRunning = Running.Count > 0;
        if (st == _upscaleOwner) { AppServices.Upscaler.Stop(); _upscaleOwner = null; }
        if (_overlays.Remove(s.Game.Id, out var ov)) ov.CloseOverlay();
        ApplyHotkeys();
        AppServices.Library.NotifyUpdated(s.Game);
        // Нет запущенных игр — освобождаем GPU-ресурсы процесса масштабирования
        if (Running.Count == 0) Task.Run(() => AppServices.Upscaler.Shutdown());
        if (AppServices.Settings.Current.RestoreLauncherOnExit && Running.Count == 0 && Application.Current.MainWindow is { } mw)
        {
            if (mw.WindowState == WindowState.Minimized) mw.WindowState = WindowState.Normal;
            mw.Activate();
        }
        if (s.DurationSeconds >= AppServices.Settings.Current.MinSessionSeconds || s.CharsRead > 0)
        {
            var charsPart = s.CharsRead > 0
                ? $" · {s.CharsRead.ToString("N0", Format.Ru)} симв." + (s.CharsPerHour > 0 ? $" ({s.CharsPerHour.ToString("N0", Format.Ru)} симв/ч)" : "")
                : "";
            AppServices.Toasts.Show("Игровая сессия завершена", $"«{s.Game.DisplayTitle}»: {Format.Duration(s.DurationSeconds)}{charsPart}. Всего: {Format.Duration(s.Game.TotalSeconds)}.", ToastKind.Success);
        }
    }

    // ======================= Масштабирование =======================
    public void ToggleUpscale(GameRunState st)
    {
        if (st.IsUpscaling || st.IsUpscaleStarting) StopUpscale(st);
        else StartUpscale(st);
    }

    public void StartUpscale(GameRunState st, bool silent = false)
    {
        if (!AppServices.Settings.Current.UpscalerEnabled)
        {
            if (!silent) AppServices.Toasts.Show("Масштабирование отключено", "Включите Upscaler в настройках.", ToastKind.Warning);
            return;
        }
        var hwnd = st.Session.GameWindow;
        if (hwnd == IntPtr.Zero || !Win32.IsWindow(hwnd))
        {
            if (!silent) AppServices.Toasts.Show("Окно игры не найдено", "Масштабирование невозможно без окна игры.", ToastKind.Warning, "Выбрать окно", () => PickWindowManually(st));
            return;
        }
        if (Win32.IsIconic(hwnd)) Win32.ShowWindow(hwnd, Win32.SW_RESTORE);
        var algo = AlgorithmOptions.FirstOrDefault(a => a.Id == st.Settings.Algorithm);
        if (algo is { Available: false })
        {
            AppServices.Toasts.Show("Алгоритм недоступен", $"{algo.Name} не поддерживается на этом GPU. Используется FSR.", ToastKind.Warning);
            st.SelectedAlgorithm = "fsr";
        }
        if (_upscaleOwner != null && _upscaleOwner != st)
        {
            AppServices.Upscaler.Stop();
            _upscaleOwner.IsUpscaling = false;
            _upscaleOwner.IsUpscaleStarting = false;
        }
        _upscaleOwner = st;
        st.IsUpscaleStarting = true;
        st.StatusText = "Запуск масштабирования…";
        if (!AppServices.Upscaler.Start(hwnd, st.Settings, new[] { Environment.ProcessId }))
        {
            st.IsUpscaleStarting = false;
            st.StatusText = null;
            _upscaleOwner = null;
            AppServices.Toasts.Show("Модуль масштабирования не запустился", "Файл Fluo.Upscaler.exe отсутствует или повреждён. Игра продолжает работать в исходном режиме.", ToastKind.Error);
            return;
        }
        Win32.SetForegroundWindow(hwnd);
        if (_overlays.TryGetValue(st.Game.Id, out var ov)) ov.PushExclusionRect();
    }

    public void StopUpscale(GameRunState st)
    {
        if (_upscaleOwner == st) AppServices.Upscaler.Stop();
        st.IsUpscaling = false;
        st.IsUpscaleStarting = false;
        st.IsPaused = false;
        st.StatusText = null;
        st.FpsText = "";
        st.ScaleInfo = "";
    }

    /// <summary>Изменение алгоритма/резкости/режима на лету.</summary>
    public void ApplySettingsLive(GameRunState st)
    {
        if (_upscaleOwner == st && (st.IsUpscaling || st.IsUpscaleStarting))
            AppServices.Upscaler.Update(st.Settings);
        if (st.Profile?.GameId == st.Game.Id)
        {
            // Индивидуальный профиль игры обновляется сразу — при следующем запуске применится автоматически
            st.Profile.Settings = st.Settings.Clone();
            AppServices.Profiles.Save(st.Profile);
        }
    }

    private void OnUpscalerEvent(JsonObject e)
    {
        var st = _upscaleOwner;
        var ev = e["event"]?.GetValue<string>();
        switch (ev)
        {
            case "started":
                if (st == null) return;
                st.IsUpscaleStarting = false;
                st.IsUpscaling = true;
                st.IsPaused = false;
                st.StatusText = null;
                st.ScaleInfo = $"{e["srcWidth"]}×{e["srcHeight"]} → {e["dstWidth"]}×{e["dstHeight"]} · {e["captureMethod"]?.ToString().ToUpperInvariant()}";
                try
                {
                    int dx = e["dstX"]!.GetValue<int>(), dy = e["dstY"]!.GetValue<int>(), dw = e["dstWidth"]!.GetValue<int>(), dh = e["dstHeight"]!.GetValue<int>();
                    st.DstRect = dw > 0 && dh > 0 ? new Win32.RECT { Left = dx, Top = dy, Right = dx + dw, Bottom = dy + dh } : null;
                }
                catch { st.DstRect = null; }
                if (_overlays.TryGetValue(st.Game.Id, out var ov)) { ov.OnUpscaleStateChanged(); ov.PushExclusionRect(); }
                break;
            case "stats":
                if (st == null) return;
                double cap = e["captureFps"]?.GetValue<double>() ?? 0, pres = e["presentFps"]?.GetValue<double>() ?? 0, hz = e["monitorHz"]?.GetValue<double>() ?? 0;
                st.MonitorHz = (int)Math.Round(hz);
                st.FpsText = $"{cap:0} → {pres:0} FPS";
                st.FpsTooltip = $"Кадры игры (захват): {cap:0.0} в секунду — частота, с которой игра реально обновляет изображение (у статичной сцены может быть низкой).\n" +
                                $"Вывод после масштабирования: {pres:0.0} в секунду.\nЧастота монитора: {hz:0} Гц.\nВремя обработки кадра: {(e["frameTimeMs"]?.GetValue<double>() ?? 0):0.00} мс.";
                break;
            case "paused":
                if (st != null) { st.IsPaused = true; st.StatusText = "Пауза (игра не в фокусе)"; }
                break;
            case "resumed":
                if (st != null) { st.IsPaused = false; st.StatusText = null; }
                break;
            case "stopped":
            {
                if (st == null) return;
                var reason = e["reason"]?.GetValue<string>();
                st.IsUpscaling = false;
                st.IsUpscaleStarting = false;
                st.IsPaused = false;
                st.FpsText = "";
                st.ScaleInfo = "";
                st.StatusText = null;
                if (_overlays.TryGetValue(st.Game.Id, out var ov2)) ov2.OnUpscaleStateChanged();
                switch (reason)
                {
                    case "sourceTooLarge":
                        AppServices.Toasts.Show("Масштабирование не требуется", "Окно игры уже занимает весь экран. Переключите игру в оконный режим с меньшим разрешением.", ToastKind.Warning);
                        break;
                    case "sourceMinimized":
                        st.StatusText = "Игра свёрнута — масштабирование остановлено";
                        break;
                    case "error":
                        AppServices.Toasts.Show("Ошибка масштабирования", "Игра продолжает работать в исходном режиме. Попробуйте другой метод захвата (GDI) или алгоритм.", ToastKind.Error);
                        break;
                }
                break;
            }
            case "error":
            {
                var msg = e["message"]?.ToString() ?? "";
                bool fatal = e["fatal"]?.GetValue<bool>() ?? false;
                if (st != null && fatal)
                {
                    st.IsUpscaling = false;
                    st.IsUpscaleStarting = false;
                    st.StatusText = null;
                }
                AppServices.Toasts.Show(fatal ? "Масштабирование остановлено" : "Предупреждение Upscaler", msg, fatal ? ToastKind.Error : ToastKind.Warning);
                break;
            }
        }
    }

    private void OnUpscalerExited(string reason)
    {
        var st = _upscaleOwner;
        if (st == null) return;
        bool wasActive = st.IsUpscaling || st.IsUpscaleStarting;
        st.IsUpscaling = false;
        st.IsUpscaleStarting = false;
        st.StatusText = null;
        st.FpsText = "";
        if (_overlays.TryGetValue(st.Game.Id, out var ov)) ov.OnUpscaleStateChanged();
        if (wasActive && reason.StartsWith("crash"))
            AppServices.Toasts.Show("Модуль масштабирования аварийно завершился", "Игра продолжает работать в исходном режиме. Подробности — в журнале (Logs\\upscaler.log).", ToastKind.Error);
        Fluo.Core.Upscale.UpscalerClient.RestoreMouseSpeedIfNeeded();
    }

    // ======================= Управление окном/игрой =======================
    public void Minimize(GameRunState st)
    {
        st.Session.Minimize();
    }

    public void Restore(GameRunState st)
    {
        st.Session.Restore();
        if (_overlays.TryGetValue(st.Game.Id, out var ov)) ov.ForceShow();
    }

    public async Task CloseGameAsync(GameRunState st)
    {
        if (st == _upscaleOwner) StopUpscale(st);
        st.StatusText = "Закрытие игры…";
        var r = await st.Session.CloseGracefullyAsync(TimeSpan.FromSeconds(6));
        st.StatusText = null;
        if (r == CloseResult.Exited || st.Session.IsEnded) return;

        // Игра не закрылась штатно (часто показывает своё окно «Выйти из игры?»)
        var owner = Application.Current.MainWindow;
        if (owner != null && owner.WindowState == WindowState.Minimized) owner.WindowState = WindowState.Normal;
        if (!AppServices.Settings.Current.ConfirmForceKill)
        {
            st.Session.ForceKill();
            return;
        }
        var choice = Dialogs.Dialogs.Choose("Игра не закрылась",
            $"«{st.Game.DisplayTitle}» не завершилась после штатного запроса на закрытие.\n\n" +
            "Возможно, игра показывает собственный диалог подтверждения выхода или сохранения — проверьте окно игры.\n\n" +
            "Принудительное завершение может привести к ПОТЕРЕ НЕСОХРАНЁННОГО ПРОГРЕССА.",
            "Вернуться к игре", "Завершить принудительно");
        if (choice == 1)
        {
            var n = st.Session.ForceKill();
            Log.Info($"Принудительное завершение «{st.Game.Title}»: {n} процесс(ов)");
        }
        else Restore(st);
    }

    public async Task TakeScreenshotAsync(GameRunState st, string source)
    {
        try
        {
            var shot = await AppServices.Screenshots.CaptureAsync(st.Game, st.Session.GameWindow, st.IsUpscaling && !st.IsPaused, source);
            if (shot != null)
            {
                if (AppServices.Settings.Current.ScreenshotSound) try { SystemSounds.Asterisk.Play(); } catch { }
                if (_overlays.TryGetValue(st.Game.Id, out var ov)) ov.FlashScreenshot();
                AppServices.Toasts.Show("Скриншот сохранён", $"{st.Game.DisplayTitle} · {shot.Width}×{shot.Height}", ToastKind.Success, seconds: 3);
            }
        }
        catch (Exception ex)
        {
            AppServices.Toasts.Show("Скриншот не сделан", ex.Message, ToastKind.Error);
        }
    }

    public void SetOverlayHidden(GameRunState st, bool hidden)
    {
        st.OverlayHiddenByUser = hidden;
        if (_overlays.TryGetValue(st.Game.Id, out var ov)) ov.UpdateVisibilityNow();
        if (hidden)
        {
            var hk = (st.Settings.UseCustomHotkeys ? st.Settings.Hotkeys : AppServices.Settings.Current.Hotkeys).ToggleOverlay;
            AppServices.Toasts.Show("Оверлей скрыт", hk.IsEmpty ? "Вернуть его можно со страницы игры." : $"Показать снова: {hk}", ToastKind.Info, seconds: 4);
        }
    }

    public void PickWindowManually(GameRunState st)
    {
        var dlg = new WindowPickerDialog(st.Session.CurrentPids);
        if (dlg.ShowFor() == 1 && dlg.Selected is { } w)
        {
            st.Session.SetManualWindow(w.Handle, w.Pid);
            Log.Info($"Окно игры выбрано вручную: {w}");
        }
    }

    public void OpenGameInLauncher(GameRunState st)
    {
        var mw = Application.Current.MainWindow;
        if (mw == null) return;
        if (mw.WindowState == WindowState.Minimized) mw.WindowState = WindowState.Normal;
        mw.Activate();
        OpenGameRequested?.Invoke(st.Game);
    }

    // ======================= Горячие клавиши =======================
    /// <summary>Регистрирует глобальный набор или набор из профиля активной игры.</summary>
    public void ApplyHotkeys()
    {
        var s = AppServices.Settings.Current;
        var set = s.Hotkeys;
        var active = ActiveState();
        if (active != null && active.Settings.UseCustomHotkeys) set = active.Settings.Hotkeys;
        var failed = AppServices.Hotkeys.Apply(set, s.HotkeysEnabled);
        var key = string.Join("|", failed);
        if (key == _lastHotkeyFailures) return; // не повторяем одно и то же предупреждение при каждом запуске игры
        _lastHotkeyFailures = key;
        if (failed.Count > 0)
            AppServices.Toasts.Show("Горячие клавиши заняты", "Не удалось назначить: " + string.Join(", ", failed) + ". Измените сочетания в настройках.", ToastKind.Warning, seconds: 8);
    }

    /// <summary>Игра, к которой относится горячая клавиша: та, чьё окно в фокусе, иначе последняя запущенная.</summary>
    private GameRunState? ActiveState()
    {
        if (Running.Count == 0) return null;
        var fg = Win32.GetForegroundWindow();
        if (fg != IntPtr.Zero)
        {
            var pid = Win32.PidOf(fg);
            var byFg = Running.FirstOrDefault(r => r.Session.GameWindow == fg || r.Session.CurrentPids.Contains(pid));
            if (byFg != null) return byFg;
        }
        return Running[^1];
    }

    private void OnHotkey(HotkeyAction a)
    {
        var st = ActiveState();
        if (st == null) return;
        switch (a)
        {
            case HotkeyAction.ToggleUpscale: ToggleUpscale(st); break;
            case HotkeyAction.ToggleOverlay:
                // Панель, убранная автоскрытием, по горячей клавише показывается (а не «скрывается ещё раз»)
                if (!st.OverlayHiddenByUser && _overlays.TryGetValue(st.Game.Id, out var ov) && ov.IsAutoHidden) ov.ForceShow();
                else SetOverlayHidden(st, !st.OverlayHiddenByUser);
                break;
            case HotkeyAction.MinimizeGame: Minimize(st); break;
            case HotkeyAction.RestoreGame: Restore(st); break;
            case HotkeyAction.Screenshot: _ = TakeScreenshotAsync(st, "hotkey"); break;
        }
    }

    public void Shutdown()
    {
        foreach (var ov in _overlays.Values.ToList()) ov.CloseOverlay();
        _overlays.Clear();
        if (_upscaleOwner != null) AppServices.Upscaler.Stop();
    }
}
