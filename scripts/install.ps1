# Installs CommandEasel for the current user, or updates it, and starts it.
#   irm https://raw.githubusercontent.com/KonyAHS/commandeasel/master/scripts/install.ps1 | iex
# From a checkout, -Build compiles the source instead of downloading the latest release.
param([switch]$Build)
$ErrorActionPreference = 'Stop'
$dir = Join-Path $env:LOCALAPPDATA 'Programs\CommandEasel'
$exe = Join-Path $dir 'commandeasel.exe'

if ($Build) {
    $root = Split-Path $PSScriptRoot
    & (Join-Path $PSScriptRoot 'build.ps1')
    $source = Join-Path $root 'target\commandeasel.exe'
} else {
    [Net.ServicePointManager]::SecurityProtocol = 'Tls12'
    $ProgressPreference = 'SilentlyContinue'
    $release = Invoke-RestMethod 'https://api.github.com/repos/KonyAHS/commandeasel/releases/latest'
    # The same file twice, once packed. Releases up to 0.3.0 only have the exe.
    $asset = $release.assets | Where-Object name -in 'commandeasel.cab', 'commandeasel.exe' | Sort-Object name | Select-Object -First 1
    $source = Join-Path $env:TEMP "commandeasel-$PID.exe"
    $download = Join-Path $env:TEMP "commandeasel-$PID$([IO.Path]::GetExtension($asset.name))"
    Invoke-WebRequest $asset.browser_download_url -OutFile $download -UseBasicParsing
    if ("sha256:$((Get-FileHash $download).Hash)" -ne $asset.digest) { throw 'The download is damaged. Please try again.' }
    if ($download -ne $source) {
        & "$env:SystemRoot\System32\expand.exe" $download $source | Out-Null
        if ($LASTEXITCODE) { throw 'The download could not be unpacked.' }
        Remove-Item $download
    }
}

$running = Get-Process commandeasel -ErrorAction Ignore
if ($running) { $running | Stop-Process -Force; $running | Wait-Process -Timeout 5 -ErrorAction Ignore }
$first = -not (Test-Path $exe)
New-Item -ItemType Directory -Force $dir | Out-Null
# Windows can keep the old exe locked for a moment after the process is gone.
$copied = $false
for ($i = 0; $i -lt 50 -and -not $copied; $i++) {
    try { Copy-Item $source $exe -Force; $copied = $true }
    catch [System.IO.IOException] { Start-Sleep -Milliseconds 100 }
}
if (-not $Build) { Remove-Item $source }
# Windows keeps the file compressed, at half the size. Where it cannot, nothing changes.
if ($copied) { & "$env:SystemRoot\System32\compact.exe" /c /exe:lzx $exe | Out-Null }

if ($first -and $copied) {
    # Later installs leave this alone, in case it was turned off on purpose.
    Set-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' CommandEasel "`"$exe`" --background"
}
$shell = New-Object -ComObject WScript.Shell
$link = $shell.CreateShortcut((Join-Path $shell.SpecialFolders('Programs') 'CommandEasel.lnk'))
$link.TargetPath = $exe
$link.Save()

$app = Start-Process $exe '--background' -PassThru
if ($app.WaitForExit(1500)) { throw "CommandEasel exited right after starting (code $($app.ExitCode))." }
if (-not $copied) { throw 'The old version is still in use, so it was started again. Nothing was updated.' }
Write-Host "Installed CommandEasel $((Get-Item $exe).VersionInfo.ProductVersion) to $dir"
