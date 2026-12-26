param(
    [string]$Version = "",
    [switch]$SkipBuild
)

$ErrorActionPreference = "Stop"
$RepoRoot = Split-Path -Parent $PSScriptRoot

if ([string]::IsNullOrWhiteSpace($Version)) {
    $cargo = Get-Content (Join-Path $RepoRoot "src-tauri\Cargo.toml") -Raw
    $Version = [regex]::Match($cargo, '(?m)^version\s*=\s*"([^"]+)"').Groups[1].Value
}

# Compute numeric PE version (X.Y.Z.N) for Inno Setup VersionInfoVersion
$corePart = ($Version -split '-')[0]
$nums = $corePart.Split('.')
$betaNum = "0"
if ($Version -match 'beta\.(\d+)') { $betaNum = $Matches[1] }
$VersionNumeric = "$($nums[0]).$($nums[1]).$($nums[2]).$betaNum"

if (-not $SkipBuild) {
    Write-Host "Building release binary v$Version..." -ForegroundColor Cyan
    $vcvars = "C:\Program Files\Microsoft Visual Studio\18\Community\VC\Auxiliary\Build\vcvars64.bat"
    if (Test-Path $vcvars) {
        cmd /c "call `"$vcvars`" >nul && set CARGO_TARGET_DIR=src-tauri\target&& cargo build --release --offline"
    } else {
        $env:CARGO_TARGET_DIR = "src-tauri\target"
        cargo build --release
    }
    if ($LASTEXITCODE -ne 0) { throw "Cargo release build failed." }
}

$iscc = Get-Command ISCC -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Source
if (-not $iscc) {
    foreach ($candidate in @(
        "C:\Program Files (x86)\Inno Setup 6\ISCC.exe",
        "C:\Program Files\Inno Setup 6\ISCC.exe"
    )) {
        if (Test-Path $candidate) { $iscc = $candidate; break }
    }
}
if (-not $iscc) { throw "Inno Setup 6 (ISCC.exe) not found." }

$DistDir = Join-Path $RepoRoot "dist"
New-Item -ItemType Directory -Force -Path $DistDir | Out-Null

$IssFile = Join-Path $RepoRoot "installer\TwitchStreamQueuePC.iss"
$ExePath = Join-Path $RepoRoot "src-tauri\target\release\twitch-stream-queue-pc.exe"

Write-Host "Compiling Inno Setup installer v$Version..." -ForegroundColor Cyan
& $iscc "/DAppVersion=$Version" "/DAppVersionNumeric=$VersionNumeric" "/DSourceExe=$ExePath" "/DOutputDirPath=$DistDir" $IssFile
if ($LASTEXITCODE -ne 0) { throw "Inno Setup compilation failed." }

$VersionedSetup = Join-Path $DistDir "TwitchStreamQueuePC-Setup-$Version.exe"
$LatestSetup = Join-Path $DistDir "TwitchStreamQueuePC-Setup.exe"
Copy-Item $VersionedSetup $LatestSetup -Force

$Hash = (Get-FileHash $VersionedSetup -Algorithm SHA256).Hash.ToLower()
"$Hash  TwitchStreamQueuePC-Setup-$Version.exe" | Out-File "$VersionedSetup.sha256" -Encoding ascii

Write-Host "Installer built: $VersionedSetup" -ForegroundColor Green
Write-Host "Versionless copy: $LatestSetup" -ForegroundColor Green
Write-Host "SHA256: $Hash" -ForegroundColor Yellow
