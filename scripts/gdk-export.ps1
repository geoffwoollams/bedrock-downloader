# gdk-export.ps1: copy a GDK game installed by the Xbox app (Minecraft for Windows by default) out of Windows with its
# files readable, for wine-pogue / Pogue on Linux.
#
# Windows keeps these games encrypted on the drive and decrypts their files only for the game itself, so a copy made
# with Explorer, or from Linux, stays encrypted. This script runs the copy inside the game's own package (Windows'
# Invoke-CommandInDesktopPackage), where Windows decrypts what is read, using the licence your account already has on
# this PC. It talks to no server itself.
#
# Before running it: install the game with the Xbox app (or Add-AppxPackage) and start it once, signed in to the
# account that owns it. For an older version (a Minecraft .msixvc from Bedrock Downloader, say), disconnect the
# network before starting it: online, the Xbox app updates it to the newest version first.
#
# Run it in Windows PowerShell (as administrator is safest):
#   powershell -ExecutionPolicy Bypass -File gdk-export.ps1
#   powershell -ExecutionPolicy Bypass -File gdk-export.ps1 -Destination C:\GDK-Export -Zip
#   powershell -ExecutionPolicy Bypass -File gdk-export.ps1 -Preview -Zip
#   powershell -ExecutionPolicy Bypass -File gdk-export.ps1 -List
#
# -PackageName  the package's name, or a part of it (*Minecraft*); -List shows the GDK games installed. Default:
#               Minecraft for Windows (Microsoft.MinecraftUWP), or Minecraft Preview (Microsoft.MinecraftWindowsBeta)
#               when only that one is installed
# -Preview      Minecraft Preview (Microsoft.MinecraftWindowsBeta), when both are installed
# -Destination  the folder the copy goes in, as <Destination>\<package name>_<version> (default C:\GDK-Export)
# -Zip          also make <package name>_<version>.zip beside it (Pogue and wine-pogue take the folder or the zip)

param(
    [string]$PackageName = "",
    [switch]$Preview,
    [string]$Destination = "C:\GDK-Export",
    [switch]$Zip,
    [switch]$List,
    [int]$TimeoutMinutes = 60
)

$ErrorActionPreference = "Stop"

function Find-GameFolder($pkg) {
    # the folder with MicrosoftGame.config: the install location, or its Content folder
    $loc = $pkg.InstallLocation
    if (-not $loc) { return $null }
    if (Test-Path -LiteralPath (Join-Path $loc "MicrosoftGame.config")) { return $loc }
    $content = Join-Path $loc "Content"
    if (Test-Path -LiteralPath (Join-Path $content "MicrosoftGame.config")) { return $content }
    return $null
}

function Test-Pe($path) {
    # a Windows program or DLL starts with "MZ"; one still encrypted doesn't
    try {
        $fs = [System.IO.File]::OpenRead($path)
        try {
            $b = New-Object byte[] 2
            if ($fs.Read($b, 0, 2) -ne 2) { return $false }
            return ($b[0] -eq 0x4D -and $b[1] -eq 0x5A)
        } finally { $fs.Close() }
    } catch { return $false }
}

function Invoke-InPackage($pkg, $appId, $batch, $marker, $what) {
    # runs the batch file inside the game's package and waits for it to write $marker
    Remove-Item -LiteralPath $marker -Force -ErrorAction SilentlyContinue
    Invoke-CommandInDesktopPackage -PackageFamilyName $pkg.PackageFamilyName -AppId $appId `
        -Command "$env:SystemRoot\System32\cmd.exe" -Args "/C `"`"$batch`"`"" | Out-Null
    $deadline = (Get-Date).AddMinutes($TimeoutMinutes)
    while (-not (Test-Path -LiteralPath $marker)) {
        if ((Get-Date) -gt $deadline) { throw "$what took more than $TimeoutMinutes minutes; giving up" }
        Start-Sleep -Seconds 2
    }
    # the line is complete once it can be read whole
    for ($i = 0; $i -lt 30; $i++) {
        $text = Get-Content -LiteralPath $marker -Raw -ErrorAction SilentlyContinue
        if ($text -match 'rc=(\d+)') { return [int]$Matches[1] }
        Start-Sleep -Seconds 1
    }
    throw "$what finished without saying how it went"
}

function Get-GdkGames {
    foreach ($p in Get-AppxPackage) {
        $dir = Find-GameFolder $p
        if ($dir) { [pscustomobject]@{ Name = $p.Name; Version = $p.Version; Folder = $dir; Package = $p } }
    }
}

function Show-GdkGames($games) {
    if ($games) { $games | Select-Object Name, Version, Folder | Format-Table -AutoSize | Out-String | Write-Host }
    else { Write-Host "No GDK games are installed for this user." }
}

if ($List) {
    Show-GdkGames @(Get-GdkGames)
    exit 0
}

$games = @(Get-GdkGames)
$release = "Microsoft.MinecraftUWP"
$beta = "Microsoft.MinecraftWindowsBeta"
if ($Preview) {
    $wanted = @($beta)
} elseif ($PackageName) {
    $wanted = @($PackageName)
} else {
    # Minecraft for Windows, else Minecraft Preview
    $wanted = @($release, $beta)
}
$pkg = $null
foreach ($w in $wanted) {
    $match = @($games | Where-Object { $_.Name -ieq $w })
    if (-not $match -and $w -match '[*?]') { $match = @($games | Where-Object { $_.Name -ilike $w }) }
    if (-not $match -and $PackageName -and -not $Preview) { $match = @($games | Where-Object { $_.Name -ilike "*$w*" }) }
    if ($match.Count -gt 1) {
        Write-Host "More than one GDK game matches '$w':"
        Show-GdkGames $match
        throw "Give the full name with -PackageName"
    }
    if ($match) { $pkg = $match[0].Package; break }
}
if (-not $pkg) {
    $plain = Get-AppxPackage | Where-Object { $wanted -icontains $_.Name } | Select-Object -First 1
    if ($plain) { throw "$($plain.Name) $($plain.Version) is installed but has no MicrosoftGame.config: it isn't a GDK build (the old UWP Minecraft isn't encrypted; copy its folder as it is)" }
    Write-Host "GDK games installed for this user:"
    Show-GdkGames $games
    throw "$($wanted -join ' or ') isn't installed for this user"
}
if (-not $PackageName -and -not $Preview -and $pkg.Name -ieq $beta) { Write-Host "Minecraft for Windows isn't installed; copying Minecraft Preview." }
$source = Find-GameFolder $pkg
if (-not $source) { throw "$($pkg.Name) has no MicrosoftGame.config: it isn't a GDK game" }

# the application to run the copy as: the package's first one ("Game" for Minecraft), from the game folder's own
# appxmanifest.xml (GDK games have no AppxManifest.xml where Get-AppxPackageManifest looks)
$appId = $null
$manifestFile = Get-ChildItem -LiteralPath $source -File | Where-Object { $_.Name -ieq "AppxManifest.xml" } | Select-Object -First 1
if ($manifestFile) {
    try {
        [xml]$manifest = Get-Content -LiteralPath $manifestFile.FullName -Raw
        $appId = @($manifest.Package.Applications.Application)[0].Id
    } catch { }
}
if (-not $appId) {
    try { $appId = @((Get-AppxPackageManifest -Package $pkg.PackageFullName).Package.Applications.Application)[0].Id } catch { }
}
if (-not $appId) { $appId = "Game" }

$name = "$($pkg.Name)_$($pkg.Version)"
$dest = Join-Path $Destination $name
$work = Join-Path $Destination ".gdk-export-work"
New-Item -ItemType Directory -Force -Path $dest, $work | Out-Null
$log = Join-Path $Destination "$name.robocopy.log"

Write-Host "Copying $($pkg.Name) $($pkg.Version)"
Write-Host "  from $source"
Write-Host "  to   $dest"
Write-Host "inside the game's package ($($pkg.PackageFamilyName)!$appId); this takes a few minutes..."

# 1. everything, read inside the package
$batch = Join-Path $work "copy-all.cmd"
$marker = Join-Path $work "copy-all.done"
@(
    "@echo off",
    "robocopy `"$source`" `"$dest`" /E /COPY:DAT /R:1 /W:1 /NP /NFL /NDL /LOG:`"$log`"",
    "> `"$marker`" echo rc=%ERRORLEVEL%"
) | Set-Content -LiteralPath $batch -Encoding Oem
$rc = (Invoke-InPackage $pkg $appId $batch $marker "Copying the game")
# files robocopy couldn't copy (exit code 8 or more): its log names them; tried again below
$failed = @()
if ($rc -ge 8) {
    $failed = @(Select-String -LiteralPath $log -Pattern 'ERROR \d+ \(0x[0-9A-Fa-f]+\) Copying File (.+)$' |
        ForEach-Object { $_.Matches[0].Groups[1].Value.Trim() } | Sort-Object -Unique)
    Write-Host "robocopy couldn't copy $($failed.Count) file(s) (exit code $rc); trying them again"
    Select-String -LiteralPath $log -Pattern 'ERROR \d+' | Select-Object -First 5 | ForEach-Object { Write-Host "    $($_.Line.Trim())" }
}

# 2. programs and DLLs that robocopy still got encrypted, and the files it couldn't copy: copied again one by one
# inside the package
$encrypted = Get-ChildItem -LiteralPath $dest -Recurse -File | Where-Object { $_.Extension -in '.exe', '.dll' -and -not (Test-Pe $_.FullName) }
$again = @()
foreach ($f in $encrypted) { $again += $f.FullName.Substring($dest.Length).TrimStart('\') }
foreach ($f in $failed) { if ($f.StartsWith($source, [StringComparison]::OrdinalIgnoreCase)) { $again += $f.Substring($source.Length).TrimStart('\') } }
$again = @($again | Sort-Object -Unique)
if ($again) {
    Write-Host "Copying $($again.Count) file(s) again..."
    $lines = @("@echo off")
    foreach ($rel in $again) {
        $target = Join-Path $dest $rel
        New-Item -ItemType Directory -Force -Path (Split-Path $target) | Out-Null
        $lines += "copy /Y /B `"$(Join-Path $source $rel)`" `"$target`" >nul || >> `"$log`" echo AGAIN FAILED $rel"
    }
    $batch = Join-Path $work "copy-programs.cmd"
    $marker = Join-Path $work "copy-programs.done"
    $lines += "> `"$marker`" echo rc=0"
    $lines | Set-Content -LiteralPath $batch -Encoding Oem
    Invoke-InPackage $pkg $appId $batch $marker "Copying the programs" | Out-Null
}

# 3. check: every file copied, every program and DLL readable
$missing = @($failed | Where-Object { $_.StartsWith($source, [StringComparison]::OrdinalIgnoreCase) } |
    Where-Object { -not (Test-Path -LiteralPath (Join-Path $dest $_.Substring($source.Length).TrimStart('\'))) })
if ($missing) {
    Write-Warning "$($missing.Count) file(s) couldn't be copied (see $log):"
    $missing | Select-Object -First 20 | ForEach-Object { Write-Host "    $_" }
    Write-Host "Close the game and the Xbox app (and let any update or install finish or pause), then run this script again."
    exit 1
}
$bad = Get-ChildItem -LiteralPath $dest -Recurse -File | Where-Object { $_.Extension -in '.exe', '.dll' -and -not (Test-Pe $_.FullName) }
$count = @(Get-ChildItem -LiteralPath $dest -Recurse -File).Count
Remove-Item -LiteralPath $work -Recurse -Force -ErrorAction SilentlyContinue
if ($bad) {
    Write-Host ""
    Write-Warning "$(@($bad).Count) file(s) are still encrypted:"
    $bad | Select-Object -First 20 | ForEach-Object { Write-Host "    $($_.FullName.Substring($dest.Length))" }
    Write-Host "Start the game once (signed in to the account that owns it; offline, so it isn't updated), close it, and run this script again."
    exit 1
}
Write-Host "Done: $count files, every program and DLL readable."

if ($Zip) {
    $zipPath = Join-Path $Destination "$name.zip"
    Remove-Item -LiteralPath $zipPath -Force -ErrorAction SilentlyContinue
    Write-Host "Making $zipPath..."
    # entry by entry, with "/" between folders: Windows PowerShell's ZipFile.CreateFromDirectory writes "\", which
    # Linux unzip tools keep in the file names
    Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
    $zipFile = [System.IO.Compression.ZipFile]::Open($zipPath, [System.IO.Compression.ZipArchiveMode]::Create)
    try {
        foreach ($f in Get-ChildItem -LiteralPath $dest -Recurse -File) {
            $entry = $f.FullName.Substring($dest.Length).TrimStart('\').Replace('\', '/')
            [System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zipFile, $f.FullName, $entry,
                [System.IO.Compression.CompressionLevel]::Optimal) | Out-Null
        }
    } finally { $zipFile.Dispose() }
    Write-Host "Done: $zipPath"
}
Write-Host ""
Write-Host "Copy $dest$(if ($Zip) { ' (or the zip)' }) to Linux and add it in Pogue."
