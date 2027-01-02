#Requires -Version 7.3
# Runs a trusted, locally built archive on an interactive Windows desktop.
# Only this test process sees the WebView2 overrides. Nothing is installed.
param(
    [Parameter(Mandatory)][string]$Archive,
    [Parameter(Mandatory)][string]$TestRoot
)
$ErrorActionPreference = 'Stop'
if (!$IsWindows -or ![Environment]::UserInteractive) { throw 'Use an interactive Windows desktop' }
if (Get-Process -Name Fluo -ErrorAction SilentlyContinue) { throw 'Close Fluo before this test' }
$root = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($TestRoot)
if (Test-Path -LiteralPath $root) { throw 'Use a new test directory' }
$messages = Get-Content -Raw -LiteralPath (Join-Path $PSScriptRoot '..\ui\src\messages.json') | ConvertFrom-Json -AsHashtable
$package = (Resolve-Path -LiteralPath $Archive).Path
Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
if (!('FluoRecoveryButton' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class FluoRecoveryButton {
    [DllImport("user32.dll")] public static extern IntPtr GetDlgItem(IntPtr parent, int id);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr handle, out uint pid);
    [DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr handle, uint msg, IntPtr wp, IntPtr lp);
}
'@
}

function Confirm-FluoRecoveryDialog {
    param([Diagnostics.Process]$Process, [string]$Expected, [string[]]$ButtonId)
    $filter = [System.Windows.Automation.PropertyCondition]::new(
        [System.Windows.Automation.AutomationElement]::ProcessIdProperty, $Process.Id)
    $deadline = [Diagnostics.Stopwatch]::StartNew()
    $scope = [System.Windows.Automation.TreeScope]
    while (!$Process.HasExited -and $deadline.Elapsed.TotalSeconds -lt 15) {
        Start-Sleep -Milliseconds 150
        $windows = [System.Windows.Automation.AutomationElement]::RootElement.FindAll($scope::Children, $filter)
        foreach ($window in $windows) {
            if ($window.Current.ClassName -ne '#32770') { continue }
            $controls = $window.FindAll($scope::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
            $buttons = @($controls | Where-Object { $_.Current.ControlType -eq [System.Windows.Automation.ControlType]::Button })
            if (!$buttons.Count) { continue }
            $text = ($controls | ForEach-Object { $_.Current.Name }) -join ' '
            if (!$text.Contains($Expected) -or $text.Contains('private-test-marker')) {
                throw 'Unexpected first dialog, wrong language or exposed settings'
            }
            $dismiss = @($buttons | Where-Object { $_.Current.AutomationId -in $ButtonId })
            if ($dismiss.Count -ne 1) { throw 'Expected a single safe dismissal button' }
            # UIA Invoke requires an active desktop. Target only the verified button of this test process.
            $item = $dismiss[0].Current
            $parent = [IntPtr]$window.Current.NativeWindowHandle
            $button = [FluoRecoveryButton]::GetDlgItem($parent, [int]$item.AutomationId)
            [uint32]$owner = 0
            if ($button -eq [IntPtr]::Zero -or $item.ProcessId -ne $Process.Id -or $item.NativeWindowHandle -ne $button.ToInt32() -or
                ![FluoRecoveryButton]::GetWindowThreadProcessId($button, [ref]$owner) -or $owner -ne $Process.Id) {
                throw 'Expected a test dialog button owned by the launcher'
            }
            if (![FluoRecoveryButton]::PostMessageW($button, 0xF5, [IntPtr]::Zero, [IntPtr]::Zero)) {
                throw 'Could not dismiss test dialog'
            }
            if (!$Process.WaitForExit(9000)) { throw 'Additional dialog or unexpected startup after dismissal' }
            return
        }
    }
    throw 'Missing recovery dialog'
}

function Test-FluoRecovery {
    param([string]$Language, [int]$Index, [bool]$MissingRuntime)
    $case = if ($MissingRuntime) { 'Runtime' } else { 'Journal' }
    $folder = Join-Path $root "$case-$Language"
    $null = & (Join-Path $PSScriptRoot 'Test-PreviewPackage.ps1') -Archive $package -ExtractTo $folder
    $app = Join-Path $folder 'Fluo.exe'
    $profile = Join-Path $folder 'PreviewData'
    [void][IO.Directory]::CreateDirectory($profile)
    $journal = Join-Path $profile 'library.db-wal'
    $settings = Join-Path $profile 'settings.json'
    [IO.File]::WriteAllText($journal, 'pending transaction')
    [IO.File]::WriteAllText($settings, (@{Language=$Language;Dummy='private-test-marker'} | ConvertTo-Json))
    $before = (Get-FileHash -LiteralPath $settings).Hash
    $start = [Diagnostics.ProcessStartInfo]::new($app)
    $start.WorkingDirectory = $folder
    $start.UseShellExecute = $false
    $start.WindowStyle = 'Hidden'
    $start.Environment['WEBVIEW2_USER_DATA_FOLDER'] = Join-Path $folder 'Browser'
    if ($MissingRuntime) {
        $key = 'Открыть страницу Microsoft в браузере?'
        $button = '7' # IDNO. Never navigate to Microsoft during the test.
        $code = 2
        $start.Environment['WEBVIEW2_BROWSER_EXECUTABLE_FOLDER'] = [IO.Directory]::CreateDirectory((Join-Path $folder 'Empty')).FullName
    } else {
        $key = 'Есть журнал SQLite, но файл library.db отсутствует. Сохраните папку целиком перед восстановлением.'
        $button = @('1','2') # IDOK or IDCANCEL for the single close button
        $code = 1
    }
    $expected = if ($Index -lt 0) { $key } else { $messages[$key][$Index] }
    if (!$expected) { throw 'Missing translation' }
    $process = [Diagnostics.Process]::Start($start)
    try {
        Confirm-FluoRecoveryDialog $process $expected $button
        if ($process.ExitCode -ne $code) { throw "Expected exit code $code" }
        if ([IO.File]::ReadAllText($journal) -cne 'pending transaction' -or
            (Get-FileHash -LiteralPath $settings).Hash -ne $before -or
            (Test-Path -LiteralPath (Join-Path $profile 'library.db'))) { throw 'Profile was overwritten' }
        [pscustomobject]@{ Case = $case; Language = $Language; ExitCode = $code; Preserved = $true }
    } finally {
        if (!$process.HasExited -and $process.Path -eq $app) {
            [void]$process.CloseMainWindow()
            if (!$process.WaitForExit(2500)) { $process.Kill(); [void]$process.WaitForExit(3000) }
        }
        $process.Dispose()
    }
}

[void][IO.Directory]::CreateDirectory($root)
foreach ($locale in @(@('en',0),@('ru',-1),@('uk',1),@('ja',2))) {
    Test-FluoRecovery $locale[0] $locale[1] $true
    Test-FluoRecovery $locale[0] $locale[1] $false
}
