param(
    [string]$Repo = "osman-ARIK/rust-optimization-anything",
    [string]$InstallDir = "$env:USERPROFILE\.local\bin"
)

$ErrorActionPreference = "Stop"

New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
$TargetExe = Join-Path $InstallDir "roa.exe"

$LocalReleaseExe = Join-Path $PSScriptRoot "target\release\roa.exe"
$LocalPackedExe = Join-Path $PSScriptRoot "roa.exe"

if (Test-Path $LocalPackedExe) {
    Copy-Item -Path $LocalPackedExe -Destination $TargetExe -Force
    Write-Host "Installed packaged roa.exe -> $TargetExe"
} elseif (Test-Path $LocalReleaseExe) {
    Copy-Item -Path $LocalReleaseExe -Destination $TargetExe -Force
    Write-Host "Installed local release build -> $TargetExe"
} elseif (-not [string]::IsNullOrWhiteSpace($Repo)) {
    $Url = "https://github.com/$Repo/releases/latest/download/roa-windows-x86_64.zip"
    $TmpZip = Join-Path $env:TEMP "roa-windows-x86_64.zip"
    $TmpDir = Join-Path $env:TEMP "roa-extract"
    if (Test-Path $TmpDir) { Remove-Item -Path $TmpDir -Recurse -Force }
    Write-Host "Downloading $Url ..."
    Invoke-WebRequest -Uri $Url -OutFile $TmpZip -UseBasicParsing
    Expand-Archive -Path $TmpZip -DestinationPath $TmpDir -Force
    Copy-Item -Path (Join-Path $TmpDir "roa.exe") -Destination $TargetExe -Force
    Remove-Item -Path $TmpZip -Force -ErrorAction SilentlyContinue
    Remove-Item -Path $TmpDir -Recurse -Force -ErrorAction SilentlyContinue
    Write-Host "Installed roa.exe from GitHub Releases -> $TargetExe"
} elseif (Get-Command cargo -ErrorAction SilentlyContinue) {
    Write-Host "Building roa.exe from source in $PSScriptRoot ..."
    Push-Location $PSScriptRoot
    cargo build --release
    Pop-Location
    Copy-Item -Path $LocalReleaseExe -Destination $TargetExe -Force
    Write-Host "Installed built roa.exe -> $TargetExe"
} else {
    throw "No pre-built roa.exe found. Pass -Repo '<owner>/<repo>' to download from GitHub Releases, or install Rust (https://rustup.rs)."
}

$UserPath = [Environment]::GetEnvironmentVariable("Path", "User")
if (-not $UserPath) { $UserPath = "" }
if ($UserPath.Split(';') -notcontains $InstallDir) {
    $NewPath = if ($UserPath.EndsWith(';') -or [string]::IsNullOrEmpty($UserPath)) {
        "$UserPath$InstallDir"
    } else {
        "$UserPath;$InstallDir"
    }
    [Environment]::SetEnvironmentVariable("Path", $NewPath, "User")
    Write-Host "Added $InstallDir to your User PATH. Restart your terminal/IDE to use 'roa' globally."
}

Write-Host ""
& $TargetExe doctor
