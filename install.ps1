[CmdletBinding()]
param(
    [switch]$Rebuild,
    [switch]$DesktopShortcut,
    [switch]$NoPath,
    [switch]$Uninstall
)

$ErrorActionPreference = "Stop"

$RootDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$BinSrc = Join-Path $RootDir "target\release\periramance.exe"
$IconPng = Join-Path $RootDir "assets\periramance.png"

$LocalAppData = if ($env:LOCALAPPDATA) { $env:LOCALAPPDATA } else { Join-Path $env:USERPROFILE "AppData\Local" }
$AppData = if ($env:APPDATA) { $env:APPDATA } else { Join-Path $env:USERPROFILE "AppData\Roaming" }
$DesktopDir = [Environment]::GetFolderPath("Desktop")
if (-not $DesktopDir) { $DesktopDir = Join-Path $env:USERPROFILE "Desktop" }

$InstallDir = Join-Path $LocalAppData "Programs\Periramance"
$BinDst = Join-Path $InstallDir "periramance.exe"
$IconDst = Join-Path $InstallDir "periramance.ico"
$StartMenuShortcut = Join-Path $AppData "Microsoft\Windows\Start Menu\Programs\Periramance.lnk"
$DesktopShortcutPath = Join-Path $DesktopDir "Periramance.lnk"

function Remove-FromUserPath([string]$Dir) {
    $current = [Environment]::GetEnvironmentVariable("Path", "User")
    if (-not $current) { return }
    $entries = $current -split ';' | Where-Object { $_ -and ($_.TrimEnd('\') -ine $Dir.TrimEnd('\')) }
    [Environment]::SetEnvironmentVariable("Path", ($entries -join ';'), "User")
}

function Add-ToUserPath([string]$Dir) {
    $current = [Environment]::GetEnvironmentVariable("Path", "User")
    $entries = @()
    if ($current) {
        $entries = $current -split ';' | Where-Object { $_ }
    }
    $exists = $entries | Where-Object { $_.TrimEnd('\') -ieq $Dir.TrimEnd('\') }
    if (-not $exists) {
        $newPath = if ($current) { "$current;$Dir" } else { $Dir }
        [Environment]::SetEnvironmentVariable("Path", $newPath, "User")
    }
}

function Write-IcoFromPng([string]$PngPath, [string]$IcoPath) {
    $pngBytes = [System.IO.File]::ReadAllBytes($PngPath)
    $header = New-Object byte[] 22
    $header[2] = 1   # Type = ICO
    $header[4] = 1   # Count = 1
    $header[6] = 0   # Width (256)
    $header[7] = 0   # Height (256)
    $header[10] = 1  # Planes
    $header[12] = 32 # BPP
    [BitConverter]::GetBytes([UInt32]$pngBytes.Length).CopyTo($header, 14)
    [BitConverter]::GetBytes([UInt32]22).CopyTo($header, 18)

    $icoBytes = New-Object byte[] (22 + $pngBytes.Length)
    [Array]::Copy($header, 0, $icoBytes, 0, 22)
    [Array]::Copy($pngBytes, 0, $icoBytes, 22, $pngBytes.Length)
    [System.IO.File]::WriteAllBytes($IcoPath, $icoBytes)
}

function New-Shortcut([string]$ShortcutPath, [string]$TargetPath, [string]$IconPath) {
    $wsh = New-Object -ComObject WScript.Shell
    $sc = $wsh.CreateShortcut($ShortcutPath)
    $sc.TargetPath = $TargetPath
    $sc.WorkingDirectory = Split-Path -Parent $TargetPath
    $sc.Description = "Monitor nativo de rendimiento CPU, GPU, RAM, disco y red (IRA)"
    if (Test-Path $IconPath) {
        $sc.IconLocation = "$IconPath,0"
    }
    $sc.Save()
}

if ($Uninstall) {
    if (Test-Path $StartMenuShortcut) { Remove-Item -Force $StartMenuShortcut }
    if (Test-Path $DesktopShortcutPath) { Remove-Item -Force $DesktopShortcutPath }
    if (Test-Path $InstallDir) { Remove-Item -Recurse -Force $InstallDir }
    Remove-FromUserPath $InstallDir
    Write-Host "Periramance desinstalado correctamente."
    exit 0
}

function Ensure-MsvcBuildEnv {
    $linkCmd = Get-Command link.exe -ErrorAction SilentlyContinue
    if ($linkCmd -and $linkCmd.Source -like "*\VC\Tools\MSVC\*") {
        return
    }
    $msvcLibs = Get-ChildItem "C:\Program Files*\Microsoft Visual Studio" -Recurse -Filter "msvcrt.lib" -ErrorAction SilentlyContinue |
        Where-Object { $_.FullName -like "*\lib\x64\msvcrt.lib" -and $_.FullName -notlike "*\onecore\*" } |
        Select-Object -First 1
    if (-not $msvcLibs) { return }

    $msvcRoot = Split-Path -Parent (Split-Path -Parent (Split-Path -Parent $msvcLibs.FullName))
    $msvcBin = Join-Path $msvcRoot "bin\Hostx64\x64"
    $msvcLib = Join-Path $msvcRoot "lib\x64"

    $sdkRoot = "C:\Program Files (x86)\Windows Kits\10"
    $sdkVer = Get-ChildItem (Join-Path $sdkRoot "Lib") -Directory -ErrorAction SilentlyContinue |
        Sort-Object Name -Descending |
        Select-Object -First 1 -ExpandProperty Name

    if (Test-Path $msvcBin) {
        $sdkBin = if ($sdkVer) { Join-Path $sdkRoot "bin\$sdkVer\x64" } else { $null }
        $extraPath = if ($sdkBin -and (Test-Path $sdkBin)) { "$msvcBin;$sdkBin" } else { $msvcBin }
        $env:PATH = "$extraPath;$env:PATH"
    }
    if ($sdkVer) {
        $umLib = Join-Path $sdkRoot "Lib\$sdkVer\um\x64"
        $ucrtLib = Join-Path $sdkRoot "Lib\$sdkVer\ucrt\x64"
        $env:LIB = "$msvcLib;$umLib;$ucrtLib" + $(if ($env:LIB) { ";$env:LIB" } else { "" })
    }
}

if ($Rebuild -or -not (Test-Path $BinSrc)) {
    Write-Host "Compilando release para Windows..."
    Ensure-MsvcBuildEnv
    Push-Location $RootDir
    try {
        cargo build --release
        if ($LASTEXITCODE -ne 0) {
            throw "Error al compilar periramance (código $LASTEXITCODE)."
        }
    } finally {
        Pop-Location
    }
}

New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
Copy-Item -Force $BinSrc $BinDst

if (Test-Path $IconPng) {
    Write-IcoFromPng -PngPath $IconPng -IcoPath $IconDst
}

New-Shortcut -ShortcutPath $StartMenuShortcut -TargetPath $BinDst -IconPath $IconDst

if ($DesktopShortcut) {
    New-Shortcut -ShortcutPath $DesktopShortcutPath -TargetPath $BinDst -IconPath $IconDst
}

if (-not $NoPath) {
    Add-ToUserPath $InstallDir
}

Write-Host "Instalado en $BinDst y registrado en el menú Inicio de Windows."
if (-not $NoPath) {
    Write-Host "Se añadió $InstallDir al PATH del usuario (abre una nueva terminal para ejecutar 'periramance')."
}
