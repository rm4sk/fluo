#Requires -Version 7.3
param([Parameter(Mandatory)][string]$Archive)
$ErrorActionPreference='Stop'
$validator=Join-Path $PSScriptRoot 'Test-PreviewPackage.ps1'
$package = & $validator -Archive $Archive
if ($package.Files -ne 9 -or !$package.Version) {throw 'Expected all nine portable files'}
$prefix=$package.Prefix
$temp=[IO.Directory]::CreateTempSubdirectory('FluoPackageTest-')
$copies=[Collections.Generic.List[string]]::new()
try {
    foreach ($entry in @("${prefix}PreviewData/library.db",'../settings.json',"${prefix}Data/settings.json","${prefix}fluo.EXE","${prefix}Upscaler/evil.dll","${prefix}Fluo.exe")) {
        $copy=Join-Path $temp.FullName ((New-Guid).ToString()+'.zip')
        $copies.Add($copy)
        Copy-Item -LiteralPath $Archive -Destination $copy
        $zip=[IO.Compression.ZipFile]::Open($copy,[IO.Compression.ZipArchiveMode]::Update)
        try { [void]$zip.CreateEntry($entry) } finally { $zip.Dispose() }
        $rejected=$false
        try { $null=& $validator -Archive $copy } catch { $rejected=$_.Exception.Message -like 'Unexpected*' }
        if (!$rejected) {throw "Accepted unexpected archive entry $entry"}
    }
    foreach ($entry in @('Fluo.exe','WebView2Loader.dll','Upscaler/Fluo.Upscaler.exe','README.md')) {
        $copy=Join-Path $temp.FullName ((New-Guid).ToString()+'.zip')
        $copies.Add($copy)
        Copy-Item -LiteralPath $Archive -Destination $copy
        $zip=[IO.Compression.ZipFile]::Open($copy,[IO.Compression.ZipArchiveMode]::Update)
        try {
            $zip.GetEntry("$prefix$entry").Delete()
            $writer=[IO.StreamWriter]::new($zip.CreateEntry("$prefix$entry").Open())
            try { $writer.Write('Wrong package') } finally { $writer.Dispose() }
        } finally { $zip.Dispose() }
        $rejected=$false
        try { $null=& $validator -Archive $copy } catch { $rejected=$true }
        if (!$rejected) {throw "Accepted broken archive entry $entry"}
    }
    foreach ($case in 'truncated','unicode','loader') {
        $copy=Join-Path $temp.FullName ((New-Guid).ToString()+'.zip')
        $copies.Add($copy)
        Copy-Item -LiteralPath $Archive -Destination $copy
        $zip=[IO.Compression.ZipFile]::Open($copy,[IO.Compression.ZipArchiveMode]::Update)
        try {
            $entry=$zip.GetEntry("${prefix}NOTICES.txt")
            $reader=[IO.StreamReader]::new($entry.Open())
            try { $text=$reader.ReadToEnd() } finally { $reader.Dispose() }
            $bad=switch ($case) {
                'truncated' { "Fluo $($package.Version) - incomplete" }
                'unicode' { $text.Replace('UNICODE, INC. LICENSE AGREEMENT - DATA FILES AND SOFTWARE','') }
                'loader' { $text.Replace('SHA256 ','SHA256 F') }
            }
            if ($bad -ceq $text) {throw "Notice fixture did not change for $case"}
            $entry.Delete()
            $writer=[IO.StreamWriter]::new($zip.CreateEntry("${prefix}NOTICES.txt").Open())
            try { $writer.Write($bad) } finally { $writer.Dispose() }
        } finally { $zip.Dispose() }
        $rejected=$false
        try { $null=& $validator -Archive $copy } catch { $rejected=$_.Exception.Message -like 'Missing notice*' }
        if (!$rejected) {throw "Accepted bad notices for $case"}
    }
    # Even a structurally valid PE can retain the builder's profile in a panic location.
    foreach ($entry in 'Fluo.exe','Upscaler/Fluo.Upscaler.exe') {
        $copy=Join-Path $temp.FullName ((New-Guid).ToString()+'.zip')
        $copies.Add($copy)
        Copy-Item -LiteralPath $Archive -Destination $copy
        $zip=[IO.Compression.ZipFile]::Open($copy,[IO.Compression.ZipArchiveMode]::Update)
        try {
            $stream=$zip.GetEntry("$prefix$entry").Open()
            try {
                $stream.Position=$stream.Length
                $encoding=if($entry -eq 'Fluo.exe'){[Text.Encoding]::UTF8}else{[Text.Encoding]::Unicode}
                $bytes=$encoding.GetBytes("$env:USERPROFILE\.cargo\registry\src\fixture.rs")
                $stream.Write($bytes,0,$bytes.Length)
            } finally { $stream.Dispose() }
        } finally { $zip.Dispose() }
        $rejected=$false
        try { $null=& $validator -Archive $copy } catch { $rejected=$_.Exception.Message -like 'Local build path*' }
        if (!$rejected) {throw "Missed a build path in $entry"}
    }
    # All three files are native x64 images, and the two apps share a version.
    $binaries = 'Fluo.exe','Upscaler/Fluo.Upscaler.exe','WebView2Loader.dll'
    foreach ($name in $binaries) {
        foreach ($replacement in $binaries) {
            if ($replacement -eq $name) { continue }
            $copy=Join-Path $temp.FullName ((New-Guid).ToString()+'.zip')
            $copies.Add($copy)
            Copy-Item -LiteralPath $Archive -Destination $copy
            $zip=[IO.Compression.ZipFile]::Open($copy,[IO.Compression.ZipArchiveMode]::Update)
            try {
                $zip.GetEntry("$prefix$name").Delete()
                $reader=$zip.GetEntry("$prefix$replacement").Open()
                try {
                    $writer=$zip.CreateEntry("$prefix$name").Open()
                    try { $reader.CopyTo($writer) } finally { $writer.Dispose() }
                } finally { $reader.Dispose() }
            } finally { $zip.Dispose() }
            $rejected=$false
            try { $null=& $validator -Archive $copy }
            catch {
                if ($_.Exception.Message -notlike "Unexpected binary metadata for $name*") { throw }
                $rejected=$true
            }
            if (!$rejected) {throw "Accepted $replacement in place of $name"}
        }
    }
    "Verified $($package.Version) and rejected $($copies.Count) modified archives"
} finally {
    # Delete only the individual copies we created directly in this temporary directory.
    foreach($file in $copies) { [IO.File]::Delete($file) }
    $temp.Delete()
}
