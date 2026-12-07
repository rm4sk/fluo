using System.IO;
using System.Windows;
using System.Windows.Controls;
using Fluo.App.Dialogs;
using Fluo.Core;
using Fluo.Core.Library;
using Fluo.Core.Media;
using Fluo.Core.Models;
using Fluo.Core.Stats;
using Fluo.Core.Vndb;

namespace Fluo.App.Services;

/// <summary>Общие действия над игрой (контекстное меню карточки и страница игры).</summary>
public static class GameActions
{
    public static event Action<Game>? OpenPageRequested;
    public static event Action<Game, string>? OpenTabRequested;

    public static ContextMenu BuildMenu(Game g)
    {
        var m = new ContextMenu();
        MenuItem Item(string header, string icon, Action a, bool enabled = true)
        {
            var mi = new MenuItem { Header = header, Icon = new TextBlock { Text = icon, FontSize = 13 }, IsEnabled = enabled };
            mi.Click += (_, _) => a();
            return mi;
        }

        bool running = AppServices.Sessions.IsRunning(g.Id);
        m.Items.Add(Item(running ? "Перейти к игре" : "Играть", "\uE768", () => AppServices.Runtime.Play(g)));
        m.Items.Add(Item("Открыть страницу игры", "\uE8A7", () => OpenPageRequested?.Invoke(g)));
        m.Items.Add(new Separator());
        m.Items.Add(Item(g.Favorite ? "Убрать из избранного" : "В избранное", g.Favorite ? "\uE735" : "\uE734", () => { g.Favorite = !g.Favorite; AppServices.Library.Save(g); }));

        var status = new MenuItem { Header = "Статус", Icon = new TextBlock { Text = "\uE8FB", FontSize = 13 } };
        foreach (var s in Enum.GetValues<GameStatus>())
        {
            var mi = new MenuItem { Header = StatisticsService.StatusName(s), IsCheckable = true, IsChecked = g.Status == s };
            var st = s;
            mi.Click += (_, _) => { g.Status = st; AppServices.Library.Save(g); };
            status.Items.Add(mi);
        }
        m.Items.Add(status);

        var cols = new MenuItem { Header = "Коллекции", Icon = new TextBlock { Text = "\uE8B7", FontSize = 13 } };
        foreach (var c in AppServices.Library.Collections)
        {
            var mi = new MenuItem { Header = c.Name, IsCheckable = true, IsChecked = c.GameIds.Contains(g.Id), StaysOpenOnClick = true };
            var col = c;
            mi.Click += (_, _) => AppServices.Library.SetInCollection(col, g, mi.IsChecked);
            cols.Items.Add(mi);
        }
        if (cols.Items.Count > 0) cols.Items.Add(new Separator());
        var newCol = new MenuItem { Header = "Новая коллекция…" };
        newCol.Click += (_, _) =>
        {
            var name = Dialogs.Dialogs.Input("Новая коллекция", "Название коллекции:");
            if (name == null) return;
            var c = AppServices.Library.CreateCollection(name);
            AppServices.Library.SetInCollection(c, g, true);
        };
        cols.Items.Add(newCol);
        m.Items.Add(cols);

        m.Items.Add(new Separator());
        m.Items.Add(Item("Открыть папку игры", "\uE838", () => Shell.OpenFolder(g.FolderPath)));
        m.Items.Add(Item("Настройки запуска…", "\uE713", () => OpenTabRequested?.Invoke(g, "settings")));
        m.Items.Add(Item("Ярлык на рабочем столе (запуск через Fluo)", "\uE71B", () => CreateShortcut(g)));
        m.Items.Add(Item("Обложка и баннер…", "\uEB9F", () => Dialogs.ArtPickerDialog.Show(g, Fluo.Core.Media.ArtKind.Cover)));
        if (g.VndbId != null) m.Items.Add(Item("Открыть на VNDB", "\uE774", () => Shell.OpenUrl(g.VndbUrl)));
        m.Items.Add(Item(g.VndbId == null ? "Определить игру (VNDB)…" : "Изменить привязку VNDB…", "\uE721", () => Identify(g)));
        if (g.VndbId != null) m.Items.Add(Item("Обновить данные VNDB", "\uE72C", () => _ = RefreshMetaAsync(g, true)));
        m.Items.Add(new Separator());
        m.Items.Add(Item(g.Hidden ? "Показывать в библиотеке" : "Скрыть из библиотеки", "\uED1A", () => { g.Hidden = !g.Hidden; AppServices.Library.Save(g); AppServices.Library.NotifyUpdated(g); }));
        m.Items.Add(Item("Удалить из библиотеки…", "\uE74D", () => Remove(g)));
        return m;
    }

    /// <summary>Ярлык «Fluo.exe --play id»: игра запускается через лаунчер с учётом времени, оверлеем и масштабированием.</summary>
    public static void CreateShortcut(Game g)
    {
        try
        {
            var desktop = Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory);
            var name = string.Concat(g.DisplayTitle.Split(Path.GetInvalidFileNameChars())).Trim();
            if (name.Length == 0) name = "Fluo game " + g.Id;
            var lnk = Path.Combine(desktop, name + ".lnk");
            var type = Type.GetTypeFromProgID("WScript.Shell") ?? throw new InvalidOperationException("WScript.Shell недоступен");
            dynamic shell = Activator.CreateInstance(type)!;
            dynamic sc = shell.CreateShortcut(lnk);
            sc.TargetPath = Environment.ProcessPath;
            sc.Arguments = $"--play {g.Id}";
            sc.WorkingDirectory = AppPaths.AppDir;
            var exe = g.ResolveExe();
            sc.IconLocation = (exe != null && File.Exists(exe) ? exe : Environment.ProcessPath) + ",0";
            sc.Description = $"{g.DisplayTitle} — запуск через Fluo";
            sc.Save();
            AppServices.Toasts.Show("Ярлык создан", lnk, ToastKind.Success);
        }
        catch (Exception ex) { Dialogs.Dialogs.Error("Не удалось создать ярлык", ex.Message); }
    }

    public static void Identify(Game g)
    {
        var dlg = new IdentifyDialog(g);
        dlg.ShowFor();
    }

    public static async Task RefreshMetaAsync(Game g, bool forceImages)
    {
        try
        {
            AppServices.Toasts.Show("Обновление данных VNDB…", g.DisplayTitle, ToastKind.Info, seconds: 2);
            await AppServices.Metadata.RefreshAsync(g, forceImages, CancellationToken.None);
            AppServices.Library.NotifyUpdated(g);
            AppServices.Toasts.Show("Данные обновлены", g.DisplayTitle, ToastKind.Success, seconds: 3);
        }
        catch (VndbException ex)
        {
            AppServices.Toasts.Show(ex.IsNetworkError ? "VNDB недоступен" : "Ошибка VNDB", ex.Message + (ex.IsNetworkError ? " Сохранённые данные не изменены." : ""), ToastKind.Warning);
        }
        catch (Exception ex) { AppServices.Toasts.Show("Ошибка обновления", ex.Message, ToastKind.Error); }
    }

    public static void Remove(Game g)
    {
        if (AppServices.Sessions.IsRunning(g.Id))
        {
            Dialogs.Dialogs.Info("Игра запущена", "Закройте игру перед удалением из библиотеки.");
            return;
        }
        var sp = new StackPanel { MaxWidth = 520 };
        sp.Children.Add(new TextBlock
        {
            Text = $"Удалить «{g.DisplayTitle}» из библиотеки?\n\nИгровые файлы НЕ будут удалены — удаляется только запись в лаунчере (история сессий, оценка, статус).\nПапка: {g.FolderPath}",
            TextWrapping = TextWrapping.Wrap, Foreground = (System.Windows.Media.Brush)Application.Current.FindResource("SubTextBrush"),
        });
        var cbFiles = new CheckBox { Content = "Также удалить скриншоты и обложки этой игры из хранилища лаунчера", Margin = new Thickness(0, 14, 0, 0) };
        var cbExclude = new CheckBox { Content = "Не добавлять эту папку при следующих сканированиях", IsChecked = true, Margin = new Thickness(0, 8, 0, 0) };
        sp.Children.Add(cbFiles);
        sp.Children.Add(cbExclude);
        var d = new DialogWindow { Heading = "Удаление из библиотеки", BodyContent = sp };
        d.AddButton("Отмена", -1);
        d.AddButton("Удалить из библиотеки", 1, "danger", true);
        if (d.ShowFor() != 1) return;
        AppServices.Library.Remove(g, cbFiles.IsChecked == true, cbExclude.IsChecked == true);
        AppServices.Toasts.Show("Игра удалена из библиотеки", g.DisplayTitle, ToastKind.Info);
    }

    public static void ChangeCover(Game g)
    {
        var f = Dialogs.Dialogs.PickFile("Выберите обложку", Dialogs.Dialogs.ImageFilter);
        if (f == null) return;
        try
        {
            var path = AppServices.Images.ImportLocal(f, AppPaths.CoversDir, ImageStore.CoverBase(g, true));
            ImageLoader.Invalidate(AppPaths.FromStoragePath(g.CoverPath));
            ImageLoader.Invalidate(path);
            g.CoverPath = AppPaths.ToStoragePath(path);
            g.CustomCover = true;
            AppServices.Library.Save(g);
        }
        catch (Exception ex) { Dialogs.Dialogs.Error("Не удалось заменить обложку", ex.Message); }
    }

    public static async Task ResetCoverAsync(Game g)
    {
        g.CustomCover = false;
        var old = g.CoverPath;
        g.CoverPath = null;
        foreach (var f in Directory.EnumerateFiles(AppPaths.CoversDir, $"{g.Id}_custom.*")) try { File.Delete(f); } catch { }
        AppServices.Library.Save(g);
        ImageLoader.Invalidate(AppPaths.FromStoragePath(old));
        if (g.VndbId != null) await RefreshMetaAsync(g, true);
    }

    public static void ChangeBanner(Game g)
    {
        var f = Dialogs.Dialogs.PickFile("Выберите баннер (широкое изображение)", Dialogs.Dialogs.ImageFilter);
        if (f == null) return;
        try
        {
            var path = AppServices.Images.ImportLocal(f, AppPaths.BannersDir, ImageStore.BannerBase(g, true));
            ImageLoader.Invalidate(path);
            g.BannerPath = AppPaths.ToStoragePath(path);
            g.CustomBanner = true;
            AppServices.Library.Save(g);
        }
        catch (Exception ex) { Dialogs.Dialogs.Error("Не удалось заменить баннер", ex.Message); }
    }

    public static async Task ResetBannerAsync(Game g)
    {
        g.CustomBanner = false;
        var old = g.BannerPath;
        g.BannerPath = null;
        foreach (var f in Directory.EnumerateFiles(AppPaths.BannersDir, $"{g.Id}_custom.*")) try { File.Delete(f); } catch { }
        AppServices.Library.Save(g);
        ImageLoader.Invalidate(AppPaths.FromStoragePath(old));
        if (g.VndbId != null) await RefreshMetaAsync(g, true);
    }

    public static void Relocate(Game g)
    {
        var f = Dialogs.Dialogs.PickFolder("Укажите новое расположение папки игры");
        if (f == null) return;
        try
        {
            AppServices.Library.Relocate(g, f);
            AppServices.Toasts.Show("Расположение обновлено", f, ToastKind.Success);
        }
        catch (Exception ex) { Dialogs.Dialogs.Error("Ошибка", ex.Message); }
    }

    /// <summary>Добавление папки с игрой вручную + выбор exe при неоднозначности + автоопределение VNDB.</summary>
    public static Game? AddFolderInteractive(string folder)
    {
        try
        {
            var det = ExecutableDetector.Detect(folder, AppServices.Settings.Current.ScanDepth);
            if (det.Candidates.Count == 0)
            {
                if (!Dialogs.Dialogs.Confirm("Исполняемый файл не найден",
                        $"В папке «{folder}» не найдено ни одного .exe. Добавить игру всё равно? Исполняемый файл можно будет указать вручную.", "Добавить"))
                    return null;
            }
            else if (!det.IsConfident && det.Candidates.Count > 1)
            {
                var pick = new ExePickerDialog(folder, det).ShowFor();
                if (pick == null) return null;
                det.Candidates.Remove(pick);
                det.Candidates.Insert(0, pick);
            }
            var g = AppServices.Library.AddFolder(folder, det);
            if (AppServices.Settings.Current.VndbAutoIdentify) AppServices.MetaQueue.EnqueueIdentify(g);
            return g;
        }
        catch (Exception ex)
        {
            Dialogs.Dialogs.Error("Не удалось добавить игру", ex.Message);
            return null;
        }
    }
}
