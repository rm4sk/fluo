namespace Fluo.Core.Library;

public sealed class ExeCandidate
{
    public string FullPath { get; init; } = "";
    public string RelativePath { get; init; } = "";
    public long Size { get; init; }
    public int Score { get; set; }
    public List<string> Reasons { get; } = new();
    public override string ToString() => $"{RelativePath} ({Score})";
}

public sealed class DetectionResult
{
    public string Engine { get; set; } = "Неизвестно";
    public List<ExeCandidate> Candidates { get; } = new();
    public ExeCandidate? Best => Candidates.Count > 0 ? Candidates[0] : null;
    /// <summary>true — лучший кандидат однозначно лучше остальных, можно выбрать автоматически.</summary>
    public bool IsConfident { get; set; }
}

/// <summary>
/// Определение движка и исполняемого файла по характерным файлам. Эвристики с баллами:
/// бонусы за признаки движка, совпадение имени с папкой, расположение в корне; штрафы за служебные exe.
/// </summary>
public static class ExecutableDetector
{
    private static readonly string[] HardExclude =
    {
        "unins", "uninstall", "setup", "install", "vcredist", "vc_redist", "dxsetup", "dxwebsetup", "directx", "dotnet",
        "crashhandler", "crashreport", "crashpad", "unitycrashhandler", "notification_helper", "updater", "update",
        "redist", "physx", "oalinst", "easyanticheat", "be_service", "7z", "winrar", "unrar", "python", "pythonw",
        "zsync", "nwjc", "payload", "chromedriver", "cefsharp.browsersubprocess", "dxwebsetup", "vcruntime",
    };

    private static readonly string[] SoftPenalty =
    {
        "config", "setting", "launcher", "patch", "tool", "editor", "regist", "language", "lang", "manual", "readme",
        "benchmark", "debug", "server", "test", "sdk", "helper", "createshortcut", "dxtory",
    };

    public static DetectionResult Detect(string folder, int maxDepth = 3)
    {
        var res = new DetectionResult();
        if (!Directory.Exists(folder)) return res;
        res.Engine = DetectEngine(folder, out var engineExeHints);

        var folderName = Path.GetFileName(folder.TrimEnd('\\'));
        foreach (var exe in EnumerateExes(folder, maxDepth))
        {
            var name = Path.GetFileNameWithoutExtension(exe).ToLowerInvariant();
            if (HardExclude.Any(x => name.StartsWith(x) || name == x)) continue;

            long size = 0;
            try { size = new FileInfo(exe).Length; } catch { }
            var rel = Path.GetRelativePath(folder, exe);
            var c = new ExeCandidate { FullPath = exe, RelativePath = rel, Size = size };
            var depth = rel.Count(ch => ch == '\\');

            c.Score += depth == 0 ? 30 : 15 - depth * 5;
            if (depth == 0) c.Reasons.Add("в корне папки");

            if (engineExeHints.Contains(name)) { c.Score += 60; c.Reasons.Add("характерно для движка " + res.Engine); }

            var sim = TitleMatcher.Similarity(name, TitleMatcher.CleanFolderName(folderName));
            if (sim > 0.6) { c.Score += (int)(sim * 30); c.Reasons.Add("имя похоже на название папки"); }

            if (SoftPenalty.Any(p => name.Contains(p))) { c.Score -= 40; c.Reasons.Add("служебная программа?"); }
            if (name.EndsWith("-32") || name.EndsWith("_32") || name.EndsWith("x86")) c.Score -= 10;
            if (name is "game" or "start" or "play") c.Score += 10;

            // Крупный exe чаще основной (но у Ren'Py/NW.js exe мелкие — компенсирует бонус движка)
            if (size > 20_000_000) c.Score += 10;
            else if (size > 2_000_000) c.Score += 6;
            else if (size < 150_000) c.Score -= 5;

            res.Candidates.Add(c);
        }
        res.Candidates.Sort((a, b) => b.Score != a.Score ? b.Score.CompareTo(a.Score) : a.RelativePath.Length.CompareTo(b.RelativePath.Length));
        res.IsConfident = res.Candidates.Count == 1 ||
                          (res.Candidates.Count > 1 && res.Candidates[0].Score - res.Candidates[1].Score >= 25);
        return res;
    }

    private static IEnumerable<string> EnumerateExes(string root, int maxDepth)
    {
        var stack = new Stack<(string dir, int depth)>();
        stack.Push((root, 0));
        while (stack.Count > 0)
        {
            var (dir, depth) = stack.Pop();
            string[] files = Array.Empty<string>(), dirs = Array.Empty<string>();
            try { files = Directory.GetFiles(dir, "*.exe"); } catch { }
            foreach (var f in files) yield return f;
            if (depth >= maxDepth) continue;
            try { dirs = Directory.GetDirectories(dir); } catch { }
            foreach (var d in dirs)
            {
                var n = Path.GetFileName(d).ToLowerInvariant();
                // Папки, где игровых exe не бывает
                if (n is "redist" or "_commonredist" or "directx" or "vcredist" or "__redist" or "lib" or "renpy" or "python" or "locales"
                    or "swiftshader" or "monobleedingedge" or "mono" or "il2cpp_data" or "crashpad" or "savedata" or "save" or "saves") continue;
                if (n.EndsWith("_data")) continue; // Unity Data
                stack.Push((d, depth + 1));
            }
        }
    }

    private static bool Has(string folder, string pattern)
    {
        try { return Directory.EnumerateFileSystemEntries(folder, pattern).Any(); } catch { return false; }
    }

    /// <summary>Определяет движок и возвращает «ожидаемые» имена exe (без расширения, в нижнем регистре).</summary>
    public static string DetectEngine(string folder, out HashSet<string> exeHints)
    {
        exeHints = new HashSet<string>();
        try
        {
            // Ren'Py: game\ + renpy\ + X.py рядом с X.exe
            if (Directory.Exists(Path.Combine(folder, "renpy")) && Directory.Exists(Path.Combine(folder, "game")))
            {
                foreach (var py in Directory.GetFiles(folder, "*.py"))
                    exeHints.Add(Path.GetFileNameWithoutExtension(py).ToLowerInvariant());
                return "Ren'Py";
            }
            // Unity: X_Data + UnityPlayer.dll
            var dataDirs = Directory.GetDirectories(folder, "*_Data");
            if (Has(folder, "UnityPlayer.dll") || dataDirs.Any(d => File.Exists(Path.Combine(d, "globalgamemanagers")) || File.Exists(Path.Combine(d, "mainData"))))
            {
                foreach (var d in dataDirs) exeHints.Add(Path.GetFileName(d)[..^5].ToLowerInvariant());
                return "Unity";
            }
            // Kirikiri / KiriKiri Z
            if (Has(folder, "*.xp3"))
            {
                exeHints.UnionWith(new[] { "krkr", "krkrz", "tvpwin32", "kirikiri" });
                return "KiriKiri";
            }
            // NScripter / ONScripter
            if (Has(folder, "nscript.dat") || Has(folder, "arc.nsa") || Has(folder, "*.nsa") || Has(folder, "0.txt") || Has(folder, "00.txt"))
            {
                exeHints.UnionWith(new[] { "nscr", "nscripter", "onscripter", "onscripter-en", "onscripter-ru" });
                return Has(folder, "onscripter*.exe") ? "ONScripter" : "NScripter";
            }
            // RPG Maker MV/MZ (NW.js + www\ или js\rmmz_*.js)
            if (Directory.Exists(Path.Combine(folder, "www")) && Has(folder, "nw.dll") ||
                File.Exists(Path.Combine(folder, "js", "rmmz_core.js")) || File.Exists(Path.Combine(folder, "www", "js", "rpg_core.js")))
            {
                exeHints.Add("game");
                return File.Exists(Path.Combine(folder, "js", "rmmz_core.js")) ? "RPG Maker MZ" : "RPG Maker MV";
            }
            // RPG Maker XP/VX/VX Ace
            if (Has(folder, "*.rgss3a") || Has(folder, "*.rgss2a") || Has(folder, "*.rgssad") || Has(folder, "RGSS*.dll") || Has(folder, "Game.ini") && Has(folder, "Game.exe"))
            {
                exeHints.Add("game");
                return "RPG Maker (RGSS)";
            }
            // RPG Maker 2000/2003
            if (Has(folder, "RPG_RT.ldb") || Has(folder, "RPG_RT.exe"))
            {
                exeHints.Add("rpg_rt");
                return "RPG Maker 2000/2003";
            }
            // TyranoBuilder / TyranoScript (NW.js / Electron)
            if (Directory.Exists(Path.Combine(folder, "tyrano")) || File.Exists(Path.Combine(folder, "resources", "app", "tyrano", "tyrano.js")) ||
                (Has(folder, "package.nw") && Has(folder, "nw.dll")))
            {
                return "TyranoBuilder";
            }
            if (File.Exists(Path.Combine(folder, "resources", "app.asar")) || Directory.Exists(Path.Combine(folder, "resources", "app")))
                return "Electron";
            if (Has(folder, "nw.dll") || Has(folder, "package.nw")) return "NW.js";
            // Siglus / RealLive
            if (Has(folder, "Scene.pck") || Has(folder, "SiglusEngine*.exe"))
            {
                exeHints.Add("siglusengine");
                return "SiglusEngine";
            }
            if (Has(folder, "Seen.txt") || Has(folder, "RealLive*.exe"))
            {
                exeHints.Add("reallive");
                return "RealLive";
            }
            // CatSystem2
            if (Has(folder, "cs2.exe") || Has(folder, "cs2conf.dll") || (Has(folder, "*.int") && Has(folder, "startup.xml")))
                return "CatSystem2";
            // BGI / Ethornell
            if (Has(folder, "BGI.exe") || Has(folder, "BGI.gdb") || Has(folder, "sysgrp.arc"))
            {
                exeHints.Add("bgi");
                return "BGI / Ethornell";
            }
            // Artemis
            if (Has(folder, "*.pfs") || Has(folder, "*.pfs.000")) return "Artemis";
            // Wolf RPG
            if (Has(folder, "Data.wolf") || Directory.Exists(Path.Combine(folder, "Data")) && Has(Path.Combine(folder, "Data"), "*.wolf"))
            {
                exeHints.Add("game");
                return "WOLF RPG Editor";
            }
            // Light.vn
            if (Has(folder, "*.vndat") || Has(folder, "LightApp*.exe")) return "Light.vn";
            // Godot
            if (Has(folder, "*.pck")) return "Godot";
            // Yu-RIS
            if (Has(folder, "*.ypf")) return "YU-RIS";
            // Unreal
            if (Directory.Exists(Path.Combine(folder, "Engine", "Binaries"))) return "Unreal Engine";
            // Malie / AdvHD / Majiro / QLIE
            if (Has(folder, "*.arc") && Has(folder, "AdvHD.exe")) { exeHints.Add("advhd"); return "AdvHD (WillPlus)"; }
            if (Has(folder, "*.arc") && Has(folder, "*.mjo")) return "Majiro";
            if (Has(folder, "*.pack") && Directory.Exists(Path.Combine(folder, "GameData"))) return "QLIE";
            if (Has(folder, "*.lib") && Has(folder, "malie*.exe")) return "Malie";
        }
        catch (Exception ex) { Log.Warn($"DetectEngine {folder}: {ex.Message}"); }
        return "Неизвестно";
    }

    /// <summary>Отпечаток игры для обнаружения перемещённых папок: имя папки + относительный путь exe + размер.</summary>
    public static string Fingerprint(string folder, string? exeRelative, long exeSize)
    {
        var name = TitleMatcher.Normalize(Path.GetFileName(folder.TrimEnd('\\')));
        return $"{name}|{(exeRelative ?? "").ToLowerInvariant()}|{exeSize}";
    }
}
