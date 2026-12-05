using System.Diagnostics;
using System.IO;
using Fluo.Core;

namespace Fluo.App.Services;

public static class Shell
{
    /// <summary>Открыть ссылку во внешнем браузере по умолчанию.</summary>
    public static void OpenUrl(string url)
    {
        try { Process.Start(new ProcessStartInfo(url) { UseShellExecute = true }); }
        catch (Exception ex) { Log.Warn("OpenUrl: " + ex.Message); }
    }

    public static void OpenFolder(string path)
    {
        try
        {
            if (Directory.Exists(path)) Process.Start(new ProcessStartInfo("explorer.exe", $"\"{path}\"") { UseShellExecute = true });
            else AppServices.Toasts.Show("Папка не найдена", path, ToastKind.Warning);
        }
        catch (Exception ex) { Log.Warn("OpenFolder: " + ex.Message); }
    }

    public static void ShowInExplorer(string file)
    {
        try { Process.Start(new ProcessStartInfo("explorer.exe", $"/select,\"{file}\"") { UseShellExecute = true }); }
        catch (Exception ex) { Log.Warn("ShowInExplorer: " + ex.Message); }
    }
}
