#Requires -Version 7.0
# Invoked in a disposable workspace by upstream.rs, once per direction.
param([Parameter(Mandatory)][ValidateSet('Create','Restore','Seed','ReadRust','Rollback','Locale')][string]$Mode)

$ErrorActionPreference = 'Stop'
$root = (Get-Location).Path
$assembly = Join-Path $root 'reference'
$profile = Join-Path $root "Тест $Mode 旅"
if ($Mode -in 'ReadRust','Rollback') {
    if (!(Test-Path -LiteralPath "$profile\library.db" -PathType Leaf) -or
        !(Test-Path -LiteralPath "$root\reference.tar" -PathType Leaf) -or
        !(Test-Path -LiteralPath "$root\Тест Seed 旅\library.db" -PathType Leaf)) { throw 'Expected a staged test profile' }
} elseif (Test-Path -LiteralPath $profile) { throw 'Expected an unused temporary profile' }
$env:PATH = "$assembly\runtimes\win-x64\native;$env:PATH"
foreach ($library in 'SQLitePCLRaw.core', 'SQLitePCLRaw.provider.e_sqlite3', 'SQLitePCLRaw.batteries_v2', 'Microsoft.Data.Sqlite', 'Fluo.Core') {
    [void][System.Reflection.Assembly]::LoadFrom("$assembly\$library.dll")
}

[Fluo.Core.AppPaths]::Initialize($profile)
if ($Mode -eq 'Locale') {
    # Exercise only the two pinned XML writers. Discovery, game launch, installed
    # tools and real configuration files are never used by this comparison.
    $referenceDir = Join-Path $profile 'Reference'
    $rustDir = Join-Path $root 'Rust 旅'
    if (!(Test-Path -LiteralPath "$root\reference.tar") -or
        !(Test-Path -LiteralPath "$rustDir\LEConfig.xml") -or
        !(Test-Path -LiteralPath "$rustDir\LRConfig.xml")) { throw 'Expected temporary XML fixtures' }
    [void][IO.Directory]::CreateDirectory($referenceDir)
    foreach ($kind in 'Le','Lr') {
        $writer = [Fluo.Core.Launch.LocaleEmulation].GetMethod("TryEnsure$($kind)Profile", [Reflection.BindingFlags]'Static,NonPublic')
        foreach ($spec in [Fluo.Core.Launch.LocaleEmulation]::All) {
            if (!$writer.Invoke($null, [object[]]@($referenceDir.psobject.BaseObject,$spec.psobject.BaseObject))) { throw 'The reference writer failed' }
        }
        $file = $kind.ToUpperInvariant() + 'Config.xml'
        $original = [Xml.Linq.XDocument]::Load((Join-Path $referenceDir $file))
        $rust = [Xml.Linq.XDocument]::Load((Join-Path $rustDir $file))
        if (![Xml.Linq.XNode]::DeepEquals($original.Root, $rust.Root)) {
            throw "Unexpected profile values for $file. Expected $($original.Root). Received $($rust.Root)"
        }
    }
    return
}

$db = [Fluo.Core.Data.Database]::new([Fluo.Core.AppPaths]::DatabaseFile)
$db.Initialize()
$settings = [Fluo.Core.Settings.SettingsService]::new()
$settings.Load()
$service = [Fluo.Core.Backup.BackupService]::new($db, $settings)
$token = [System.Threading.CancellationToken]::None
$sample = Join-Path $root 'Fluo.App\Assets\fluo.png'

if ($Mode -in 'ReadRust','Rollback') {
    $changed = $Mode -eq 'ReadRust'
    $expectedTheme = if ($changed) { 'Lagoon' } else { 'Peony' }
    $expectedNote = if ($changed) { 'Правка Rust 旅' } else { 'До перехода' }
    $games = $db.GetAllGames()
    $states = $db.GetSyncStates()
    if ([Fluo.Core.Data.Database]::IntegrityCheck($db.FilePath) -ne 'ok' -or
        $games.Count -ne 1 -or $db.GetCollections().Count -ne 1 -or $db.CountTranslations() -ne 1) {
        throw 'Unexpected local library after transition'
    }
    $game = $games[0]
    if ($game.Notes -cne $expectedNote -or $settings.Current.Theme -ne $expectedTheme -or
        $game.TotalSeconds -ne 123 -or $game.TotalCharsRead -ne 42 -or $db.GetSessions($game.Id).Count -ne 1 -or
        $states.Count -ne 1 -or !$states[0].Pending -or $states[0].GameId -ne $game.Id -or
        $states[0].Attempts -ne 2 -or $states[0].LocalValue -cne 'Отложено 旅') {
        throw 'Changes, session or pending VNDB operation differ'
    }
    $shots = $db.GetScreenshots($game.Id)
    if ($shots.Count -ne 1 -or $shots[0].Note -cne 'Оригинал 旅') { throw 'Screenshot missing' }
    foreach ($stored in $game.CoverPath, $shots[0].FilePath) {
        $media = [Fluo.Core.AppPaths]::FromStoragePath($stored)
        if ((Get-FileHash -LiteralPath $media).Hash -ne (Get-FileHash -LiteralPath $sample).Hash) {
            throw 'Unexpected direct profile media'
        }
    }
    if ($changed) {
        $game.Notes = 'Ответ Fluo.Core'
        $db.UpdateGame($game)
        $settings.Update({param($s) $s.Theme = 'Iris'})
    }
    return
}

if ($Mode -in 'Create','Seed') {
    $settings.Update({
        param($s)
        $s.Theme = 'Peony'
        $s.StatsMonths = 18
        $s.ReadingAfkSeconds = 47
        $s.TranslateEnabled = $true
        $s.TranslateAuto = $true
        $s.TranslateService = 'mymemory'
        $s.TranslateTarget = 'it'
        $s.VndbAutoIdentify = $false
        $s.VndbAutoLinkThreshold = 0.83
        $s.VndbRefreshDays = 17
        $s.VndbTitleLanguage = 'original'
        $s.VndbUseScreenshotAsBanner = $false
        $s.ReadingTrackClipboard = $false
        $s.ReadingTrackWebSocketServer = $true
        $s.ReadingTrackWebSocketClient = $false
        $s.ProcessGraceSeconds = 13
        $s.NtleasArgsRu = '"C1251"'
        $s.CountOnlyWhenForeground = $false
        $s.StatsTopGenres = 15
        $s.StatsIncludeHidden = $false
        $s.AnimationsEnabled = $false
        $s.VndbSyncEnabled = $false
        $s.AutoInstallUpdates = $false
        $s.CheckUpdatesOnStartup = $false
        $s.LastUpdateCheckUtc = [DateTimeOffset]::FromUnixTimeSeconds(1712345678).UtcDateTime
        $s.SkippedUpdateVersion = '1.7.0'
    })
    $game = [Fluo.Core.Models.Game]::new()
    $game.Title = 'Лето 旅'
    $game.FolderPath = [IO.Directory]::CreateDirectory((Join-Path $root 'Пример 旅')).FullName
    [IO.File]::WriteAllText((Join-Path $game.FolderPath 'demo.exe'), 'inert fixture')
    $game.LaunchArgs = '--demo'
    $game.SteamAppId = 42
    $game.LaunchViaSteam = $true
    $game.ExePath = 'demo.exe'
    $game.Status = 'Playing'
    $game.Favorite = $true
    # InsertGame only persists initial fields. Art is saved by UpdateGame in v1.7.1.
    $id = $db.InsertGame($game)
    $game.CoverPath = '@Covers\1.png'
    $game.CustomCover = $true
    Copy-Item -LiteralPath $sample -Destination "$profile\Covers\1.png"
    $folder = [IO.Directory]::CreateDirectory("$profile\Screenshots\$id")
    $file = Join-Path $folder.FullName '旅.png'
    Copy-Item -LiteralPath $sample -Destination $file
    $shot = [Fluo.Core.Models.Screenshot]::new()
    $shot.GameId = $id
    $shot.FilePath = [Fluo.Core.AppPaths]::ToStoragePath($file)
    $shot.CreatedUtc = $shot.AddedUtc = [DateTime]::UtcNow.AddDays(-1)
    $shot.Width = $shot.Height = 512
    $shot.FileSize = (Get-Item -LiteralPath $file).Length
    $shot.Note = 'Оригинал 旅'
    [void]$db.AddScreenshot($shot)
    $db.UpdateGame($game)
    $db.SetInCollection($db.CreateCollection('Прочитать'), $id, $true)
    $session = $db.StartSession($id, 'demo.exe')
    $db.EndSession($session, 123, 'Completed', 42, 3)
    [void]$db.RecalculatePlaytime($id)
    $db.SaveTranslation('demo', 'lingva', 'ru', 'Лето')
    if ($Mode -eq 'Seed') {
        $game.Notes = 'До перехода'
        $db.UpdateGame($game)
        $state = [Fluo.Core.Data.SyncFieldState]::new()
        $state.GameId = $id
        $state.Field = 'notes'
        $state.VndbId = 'v42'
        $state.LocalValue = 'Отложено 旅'
        $state.Pending = $true
        $state.Attempts = 2
        $db.SaveSyncState($state)
        return
    }
    [void]$service.CreateAsync("$root\from-csharp.fluobackup", $true, $null, $token).GetAwaiter().GetResult()
    return
}

$archive = Join-Path $root 'from-rust.fluobackup'
$report = $service.VerifyAsync($archive, $token).GetAwaiter().GetResult()
if (!$report.Ok) { throw ($report.Errors -join ', ') }
[Microsoft.Data.Sqlite.SqliteConnection]::ClearAllPools()
[void]$service.Restore($archive)
$db.Initialize()
$settings.Load()
if ([Fluo.Core.Data.Database]::IntegrityCheck($db.FilePath) -ne 'ok') { throw 'SQLite integrity error' }
$games = $db.GetAllGames()
if ($games.Count -ne 1 -or $db.GetCollections().Count -ne 1 -or $db.CountTranslations() -ne 2) {
    throw 'Missing library records'
}
$translator = [Fluo.Core.Translation.TranslationService]::new($db, $settings)
try {
    if ($translator.GetCached('Sample 旅', 'lingva', 'ru') -ne 'Пример 旅') {
        throw 'Translation cache mismatch'
    }
} finally {
    $translator.Dispose()
}
$game = $games[0]
if ($game.Release.Id -ne 'r56' -or $game.Release.Title -ne 'Перевод' -or $game.Release.Rtype -ne 'complete' -or
    $game.Release.Official -or !$game.Release.Patch -or !$game.Release.Mtl -or $game.Release.Languages[0] -ne 'ru' -or
    $game.Release.Publishers[0] -ne 'Sample team') {
    throw 'VNDB edition mismatch'
}
$meta = $db.GetMeta("v42")
$ch = $meta.Characters[0]
if ($meta.CharactersVersion -ne 2 -or $ch.Id -ne 'c17' -or $ch.Original -ne 'リナ' -or
    $ch.Role -ne 'main' -or $ch.Birthday[1] -ne 12 -or $ch.Age -ne 23 -or $ch.SexSpoiler -ne 'm' -or
    $ch.Aliases[0] -ne 'Lin' -or $ch.VoiceActors[0].Name -ne 'Test Voice' -or
    $ch.Traits[0].Group -ne 'Personality' -or $ch.Traits[0].Spoiler -ne 1 -or
    [Fluo.Core.Vndb.VndbMarkup]::ToPlainText($ch.Description, $true) -ne 'Guide' -or
    [Fluo.Core.Vndb.VndbMarkup]::ToPlainText($ch.Description, $false) -ne 'Guide Plot') {
    throw 'Character cache mismatch'
}
if ($game.VndbId -ne 'v42' -or $game.IdentifyState -ne 'Linked' -or $game.Title -ne 'Лето 旅' -or
    $meta.VndbId -ne 'v42' -or $meta.Genres[0] -ne 'Комедия' -or $meta.AgeRating -ne 15 -or
    $meta.Rating -ne 87.5 -or $meta.Titles[0].Lang -ne 'ru' -or $meta.Description -ne 'Пример' -or
    $meta.Developers[0] -ne 'Sample Studio' -or $meta.FetchedUtc.Year -lt 2020) {
    throw 'VNDB metadata mismatch'
}
if ($game.TotalSeconds -ne 183 -or $game.TotalCharsRead -ne 50 -or $db.GetSessions($game.Id).Count -ne 2) {
    throw 'Session totals differ'
}
if (!$game.Hidden -or !$game.Favorite -or $game.UserRating -ne 8.7 -or $game.UserReview -ne 'Проверка 旅' -or
    $game.Notes -ne 'Rust → Fluo' -or $game.Status -ne 'Paused') { throw 'Game fields differ' }
if ($game.LaunchArgs -ne '--demo 旅' -or $game.Locale -ne 'ru-RU' -or $game.LocaleMethod -ne 'LocaleRemulator' -or
    $game.LaunchViaSteam -or $game.SteamAppId -ne 42 -or $game.ExtraProcessNames -ne 'reader.exe') {
    throw 'Launch settings differ'
}
$prefs = $settings.Current
if (!$prefs.CheckUpdatesOnStartup -or $prefs.AutoInstallUpdates -or $prefs.SkippedUpdateVersion -cne '1.8.0' -or
    $prefs.LastUpdateCheckUtc -ne [DateTimeOffset]::FromUnixTimeSeconds(1800000000).UtcDateTime) {
    throw 'Release check preferences differ'
}
if (!$prefs.DiscordRpcEnabled -or $prefs.DiscordRpcMode -ne 'All' -or
    $prefs.DiscordShowCover -or $prefs.DiscordShowCharsRead -or !$prefs.DiscordHideNsfw -or
    $prefs.DiscordClientId -ne '123456789012345678' -or
    [Fluo.Core.Discord.DiscordPresenceService]::DefaultClientId -ne '1586829481941925930') {throw 'Discord preference mismatch'}
if ($prefs.VndbUserId -ne 'u713' -or $prefs.VndbUsername -ne 'Fluo-Test' -or
    !$prefs.VndbPermissions.Contains('listread') -or !$prefs.VndbPermissions.Contains('listwrite') -or
    $prefs.VndbSyncEnabled -or $prefs.VndbPlaytimeConsent -or $prefs.VndbTokenCheckedUtc.Year -lt 2020 -or
    [Fluo.Core.Vndb.VndbTokenStore]::Exists) { throw 'Restored VNDB account metadata differs or contains a token' }
if (!$prefs.VndbAutoIdentify -or $prefs.VndbAutoLink -or !$prefs.VndbAutoRefresh -or !$prefs.VndbUseScreenshotAsBanner -or
    $prefs.VndbAutoLinkThreshold -ne 0.96 -or $prefs.VndbRefreshDays -ne 25 -or $prefs.VndbTitleLanguage -ne 'ru') {
    throw 'Metadata queue preferences differ'
}
$states=$db.GetSyncStates()
$statusState=$states |Where-Object Field -eq 'status'
$voteState=$states |Where-Object Field -eq 'vote'
$noteState=$states |Where-Object Field -eq 'notes'
if (!$prefs.VndbInitialSyncDone -or $states.Count -ne 3 -or !$statusState.Pending -or
    $statusState.LocalValue -ne '3' -or $statusState.ServerValue -ne '1' -or $statusState.VndbId -ne 'v42' -or
    !$statusState.ServerKnown -or $voteState.ConflictKind -ne 'conflict' -or $voteState.ConflictValue -ne '93' -or
    $noteState.Pending -or !$noteState.SyncedUtc -or $game.VndbNotes -cne 'Список 旅') {throw 'Sync state mismatch'}
$syncCases=Get-Content -Raw -LiteralPath 'sync-cases.json' | ConvertFrom-Json
foreach ($case in $syncCases.status) {
    $current=[Fluo.Core.Models.GameStatus][int]$case.current
    $mapped=[Fluo.Core.Vndb.VndbSyncService]::StatusFromServer($case.labels, $current)
    if ([int]$mapped -ne $case.rust) {throw 'Status mapping mismatch'}
}
if ([Fluo.Core.Vndb.VndbSyncService]::StripPlaytime($syncCases.note) -cne $syncCases.stripped) {throw 'Notes mismatch'}
foreach ($case in (Get-Content -Raw -LiteralPath 'match-cases.json' | ConvertFrom-Json)) {
    $entry = [Fluo.Core.Models.VnCandidate]::new()
    $entry.AllNames.Add($case.title)
    $entry.Aliases.Add($case.alias)
    $score = [Fluo.Core.Vndb.MetadataService]::ScoreCandidate($case.query, $entry)
    if ([Math]::Abs($score - $case.score) -gt 0.000001) {
        throw "VNDB match score differs for $($case.query)"
    }
}
if (!$prefs.TranslateEnabled -or !$prefs.TranslateAuto -or $prefs.TranslateService -ne 'lingva' -or
    $prefs.TranslateTarget -ne 'ru' -or $prefs.LingvaInstance -ne 'https://example.invalid') {
    throw 'Translation settings differ'
}
if ($prefs.PlaytimeTrackingMode -ne 'Reading' -or $prefs.ReadingAfkSeconds -ne 54 -or
    $prefs.ReadingTrackClipboard -or $prefs.ReadingTrackWebSocketServer -or !$prefs.ReadingTrackWebSocketClient -or
    $prefs.ReadingWebSocketUrl -ne 'ws://127.0.0.1:7654/hook' -or $prefs.ReadingIgnorePunctuation) {
    throw 'Reading preferences differ'
}
foreach ($case in (Get-Content -Raw -LiteralPath 'reading-cases.json' | ConvertFrom-Json)) {
    if ([Fluo.Core.Reading.TextStatsCounter]::CountChars($case.text, $case.ignore) -ne $case.chars -or
        [Fluo.Core.Reading.TextStatsCounter]::IsLikelyClipboardNovelText($case.text) -ne $case.likely) {
        throw 'Reader comparison failed'
    }
}
if ($prefs.MinSessionSeconds -ne 14 -or $prefs.ProcessGraceSeconds -ne 13 -or $prefs.IdleTimeoutMinutes -ne 2 -or
    !$prefs.CountOnlyWhenForeground -or $prefs.NtleasArgsRu -ne '"C1251"' -or $prefs.LocaleRemulatorPath -ne 'Z:\LRProc.exe') {
    throw 'Playtime or locale preferences differ'
}
if ($prefs.Theme -ne 'Lagoon' -or !$prefs.AnimationsEnabled -or !$prefs.ShowHiddenGames -or $prefs.ViewMode -ne 'List') {
    throw 'Settings differ'
}
if (!$prefs.StatsIncludeHidden -or $prefs.StatsMonths -ne 6 -or $prefs.StatsTopGenres -ne 15) {
    throw 'Statistics settings mismatch'
}
$stats = [Fluo.Core.Stats.StatisticsService]::Compute($games, $db, $prefs.StatsIncludeHidden, $prefs.StatsTopGenres, $prefs.StatsMonths)
if ($stats.TotalGames -ne 1 -or $stats.ScreenshotsCount -ne 2 -or $stats.AverageUserRating -ne 8.7 -or
    $stats.TotalCharsRead -ne 50 -or $stats.TotalLinesRead -ne 5 -or $stats.UserRatingDistribution[7].Value -ne 1) {
    throw 'Statistics mismatch'
}
$expected = (Get-FileHash -LiteralPath $sample).Hash
$shots = $db.GetScreenshots($game.Id)
if ($shots.Count -ne 2 -or $shots[0].Source -ne 'import' -or $shots[1].Note -ne 'Оригинал 旅') {
    throw 'Screenshot ordering or metadata mismatch'
}
foreach ($shot in $shots) {
    if ($shot.Width -ne 512 -or $shot.Height -ne 512 -or $shot.FileSize -ne (Get-Item -LiteralPath $sample).Length -or
        !$shot.FilePath.StartsWith("@Screenshots\$($game.Id)\") -or $shot.AddedUtc.Year -le 1) {
        throw 'Invalid screenshot record'
    }
}
foreach ($stored in $game.CoverPath, $game.BannerPath, $shots[0].FilePath, $shots[1].FilePath) {
    $file = [Fluo.Core.AppPaths]::FromStoragePath($stored)
    if ((Get-FileHash -LiteralPath $file).Hash -ne $expected) { throw "Media mismatch for $stored" }
}
'1.7.1 -> Rust -> 1.7.1 OK. SQLite, settings, sessions, translations, gallery, media and review verified.'
