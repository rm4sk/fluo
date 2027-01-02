#Requires -Version 7.3
# Read-only rehearsal for the transition from the verified 1.7.1 portable package.
# Never executes, extracts, deletes, moves or replaces files from either input.
param(
    [Parameter(Mandatory)][string]$Installation,
    [Parameter(Mandatory)][string]$ReferenceZip,
    [Parameter(Mandatory)][ValidatePattern('^[0-9a-fA-F]{64}$')][string]$ReferenceSha256
)
$ErrorActionPreference='Stop'
. (Join-Path $PSScriptRoot 'PreviewPaths.ps1')
function Get-FluoDigest([IO.Stream]$Stream) {
    [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($Stream))
}
$folder=Get-Item -LiteralPath $Installation -Force
if (!$folder.PSIsContainer -or $folder.PSProvider.Name -ne 'FileSystem' -or !$folder.Parent) { throw 'Expected a local application directory' }
for($parent=$folder; $null -ne $parent; $parent=$parent.Parent) {
    if($parent.Attributes -band [IO.FileAttributes]::ReparsePoint) {throw 'Use a directory without reparse points'}
}
$ownedByRust=@(Get-FluoPreviewFiles)
$source=[IO.File]::OpenRead((Get-Item -LiteralPath $ReferenceZip).FullName)
try {
    if((Get-FluoDigest $source) -ne $ReferenceSha256) {throw 'Reference digest mismatch'}
    $source.Position=0
    $zip=[IO.Compression.ZipArchive]::new($source,[IO.Compression.ZipArchiveMode]::Read,$true)
    try {
        $items=[Collections.Generic.Dictionary[string,object]]::new([StringComparer]::OrdinalIgnoreCase)
        $directories=[Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
        $total=0L
        if($zip.Entries.Count -gt 10000) {throw 'Reference entry limit exceeded'}
        foreach($entry in $zip.Entries) {
            $name=$entry.FullName.Replace('\','/')
            if($name -ceq 'Fluo/') {continue}
            if(!$name.StartsWith('Fluo/',[StringComparison]::Ordinal)) {throw 'Reference must have a Fluo directory'}
            $path=$name.Substring(5)
            if ($path.EndsWith('/')) { $path=$path.Substring(0,$path.Length-1) }
            $parts=$path.Split('/')
            foreach ($part in $parts) {
                if(!$part -or $part -match '[\x00-\x1f<>:"|?*]|[. ]$|^(con|prn|aux|nul|com[0-9¹²³]|lpt[0-9¹²³])(\.|$)') {
                    throw 'Reference has an unsafe path'
                }
            }
            if($parts[0] -in 'Data','PreviewData','Profiles','Backups','Covers','Banners','Screenshots' -or
                ($entry.ExternalAttributes -band 0x400) -or (($entry.ExternalAttributes -shr 16) -band 0xf000) -eq 0xa000) {
                throw 'Reference contains a link or profile data'
            }
            if ($name.EndsWith('/')) {
                [void]$directories.Add($path)
            }
            $index=$path.IndexOf('/')
            while ($index -ge 0) {
                [void]$directories.Add($path.Substring(0,$index))
                $index=$path.IndexOf('/',$index+1)
            }
            if ($name.EndsWith('/')) {continue}
            if ($entry.Length -eq 0 -and $path -match '\.(dll|exe)$') {throw 'Reference contains an empty program file'}
            $total+=$entry.Length
            if ($entry.Length -gt 512MB -or $total -gt 2GB -or !$items.TryAdd($path,$entry)) {throw 'Reference contains duplicate or oversized files'}
        }
        if(!$items.ContainsKey('Fluo.exe') -or !$items.ContainsKey('portable.txt')) {throw 'Reference must include the portable launcher and marker'}
        if($directories.Overlaps($items.Keys)) {throw 'Reference has a path used as both a file and directory'}
        $report=foreach($pair in $items.GetEnumerator()) {
            $path=$pair.Key
            $status='Protected'
            if($path -in $ownedByRust -or $path -match '\.(dll|exe)$') {
                $cursor=$folder.FullName
                $status='Check'
                foreach($part in $path.Split('/')) {
                    $cursor=Join-Path $cursor $part
                    if(!(Test-Path -LiteralPath $cursor)) {$status='Missing';break}
                    if((Get-Item -LiteralPath $cursor -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) {
                        $status='Protected'; break
                    }
                }
                if($status -eq 'Check') {
                    if(!(Test-Path -LiteralPath $cursor -PathType Leaf)) {$status='Protected'}
                    else {
                        $status='KeepModified'
                        if((Get-Item -LiteralPath $cursor -Force).Length -eq $pair.Value.Length) {
                            $stream=$pair.Value.Open()
                            try {$expected=Get-FluoDigest $stream} finally {$stream.Dispose()}
                            if((Get-FileHash -LiteralPath $cursor -Algorithm SHA256).Hash -eq $expected) {
                                $status=if($path -in $ownedByRust){'Replacement'}else{'LegacyMatch'}
                            }
                        }
                    }
                }
            }
            [pscustomobject]@{Path=$path; Status=$status}
        }
        $report | Sort-Object Path
    } finally { $zip.Dispose() }
} finally { $source.Dispose() }
