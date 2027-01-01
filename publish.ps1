# Windows PowerShell or pwsh. Publish a local release to an unversioned directory.
[CmdletBinding()]
param([Parameter(Mandatory=$true)][string]$OutputDirectory, [switch]$UseGitLogin, [switch]$NoShortcut)
$ErrorActionPreference = 'Stop'
$root = (Get-Item -LiteralPath $OutputDirectory).FullName
$appDir = Join-Path $root 'Sona'
$exe = Join-Path $appDir 'Sona.exe'
$source = Join-Path $PSScriptRoot 'target\release\sona.exe'
$version = (Get-Content -LiteralPath (Join-Path $PSScriptRoot 'tauri.conf.json') -Raw | ConvertFrom-Json).version
if ((Get-Item -LiteralPath $source).VersionInfo.ProductVersion -ne $version) { throw 'Build the current release first.' }
if (Get-Process -Name Sona -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe }) { throw 'Exit Sona from its tray menu before publishing.' }
if (Test-Path -LiteralPath $appDir) {
    $existing = Get-Item -LiteralPath $appDir
    if (!$existing.PSIsContainer -or ($existing.Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw 'Unsafe destination.' }
}
$null = [IO.Directory]::CreateDirectory($appDir)
& (Join-Path $PSScriptRoot 'prepare.ps1') -UseGitLogin:$UseGitLogin
if (!$NoShortcut) {
    $desk = [Environment]::GetFolderPath('DesktopDirectory')
    $link = Join-Path $desk 'Sona.lnk'
    $shell = New-Object -ComObject WScript.Shell
    $shortcut = $shell.CreateShortcut($link)
    if ((Test-Path -LiteralPath $link) -and [IO.Path]::GetFileName($shortcut.TargetPath) -ne 'Sona.exe') {
        throw 'The existing desktop shortcut belongs to another application.'
    }
}
$srcAssets = Join-Path $PSScriptRoot 'assets'
$entries = @(Get-ChildItem -LiteralPath (Join-Path $srcAssets 'licenses') -Recurse -File) +
    @(Get-Item -LiteralPath (Join-Path $srcAssets 'onnxruntime.dll')) +
    @(Get-Item -LiteralPath (Join-Path $PSScriptRoot 'README.txt')) + @(Get-Item -LiteralPath $source)
foreach ($entry in $entries) {
    $to = if ($entry.FullName -eq $source) { $exe } else { Join-Path $appDir $entry.FullName.Substring($PSScriptRoot.Length+1) }
    $null = [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($to))
    $expected = (Get-FileHash -LiteralPath $entry.FullName).Hash
    if ((Test-Path -LiteralPath $to) -and ((Get-FileHash -LiteralPath $to).Hash -eq $expected)) { continue }
    $temp = $to + '.' + [Guid]::NewGuid().ToString('N') + '.tmp'
    try {
        Copy-Item -LiteralPath $entry.FullName -Destination $temp
        if ((Get-FileHash -LiteralPath $temp).Hash -ne $expected) { throw "Copy failed for $to" }
        if (Test-Path -LiteralPath $to) { [IO.File]::Replace($temp,$to,[System.Management.Automation.Language.NullString]::Value) }
        else { [IO.File]::Move($temp,$to) }
    } finally { if (Test-Path -LiteralPath $temp) { Remove-Item -LiteralPath $temp -Force } }
}
if ($NoShortcut) { return }
$shortcut.TargetPath = $exe
$shortcut.Arguments = ''
$shortcut.WorkingDirectory = $appDir
$shortcut.Description = 'Sona'
$shortcut.IconLocation = "$exe,0"
$shortcut.WindowStyle = 1
$shortcut.Save()
$check = $shell.CreateShortcut($link)
if (($check.TargetPath -ne $exe) -or ($check.WorkingDirectory -ne $appDir) -or ($check.Arguments -ne '') -or !(Test-Path -LiteralPath $check.TargetPath)) { throw 'Shortcut verification failed.' }
[PSCustomObject]@{Version=$version; Shortcut=$link; Target=$check.TargetPath; Hash=(Get-FileHash -LiteralPath $exe).Hash}
