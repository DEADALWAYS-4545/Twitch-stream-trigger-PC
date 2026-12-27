param(
    [string]$Version = "",
    [ValidateSet("x64", "arm64")]
    [string]$Arch = "x64",
    [switch]$SkipBuild
)

$ErrorActionPreference = "Stop"
$RepoRoot = Split-Path -Parent $PSScriptRoot

if ([string]::IsNullOrWhiteSpace($Version)) {
    $cargo = Get-Content (Join-Path $RepoRoot "src-tauri\Cargo.toml") -Raw
    $Version = [regex]::Match($cargo, '(?m)^version\s*=\s*"([^"]+)"').Groups[1].Value
}

$corePart = ($Version -split '-')[0]
$nums = $corePart.Split('.')
$betaNum = "0"
if ($Version -match 'beta\.(\d+)') { $betaNum = $Matches[1] }
$VersionNumeric = "$($nums[0]).$($nums[1]).$($nums[2]).$betaNum"

$isArm = $Arch -eq "arm64"
$targetTriple = if ($isArm) { "aarch64-pc-windows-msvc" } else { "x86_64-pc-windows-msvc" }
$archSuffix = if ($isArm) { "-arm64" } else { "" }
$archAllowed = if ($isArm) { "arm64" } else { "x64compatible" }
$archInstall64 = if ($isArm) { "arm64" } else { "x64compatible" }

if (-not $SkipBuild) {
    Write-Host "Building release binary v$Version ($Arch)..." -ForegroundColor Cyan
    $vcvars = "C:\Program Files\Microsoft Visual Studio\18\Community\VC\Auxiliary\Build\vcvars64.bat"
    if ((Test-Path $vcvars) -and (-not $isArm)) {
        cmd /c "call `"$vcvars`" >nul && set CARGO_TARGET_DIR=src-tauri\target&& cargo build --release --offline"
    } else {
        $env:CARGO_TARGET_DIR = "src-tauri\target"
        cargo build --release --target $targetTriple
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
$ExeTargetPath = Join-Path $RepoRoot "src-tauri\target\$targetTriple\release\twitch-stream-queue-pc.exe"
$ExeDefaultPath = Join-Path $RepoRoot "src-tauri\target\release\twitch-stream-queue-pc.exe"
$ExePath = if (Test-Path $ExeTargetPath) { $ExeTargetPath } else { $ExeDefaultPath }
if (-not (Test-Path $ExePath)) { throw "Release binary not found at $ExePath" }

Write-Host "Compiling Inno Setup installer v$Version ($Arch)..." -ForegroundColor Cyan
& $iscc `
    "/DAppVersion=$Version" `
    "/DAppVersionNumeric=$VersionNumeric" `
    "/DSourceExe=$ExePath" `
    "/DOutputDirPath=$DistDir" `
    "/DArchSuffix=$archSuffix" `
    "/DArchAllowed=$archAllowed" `
    "/DArchInstall64=$archInstall64" `
    $IssFile
if ($LASTEXITCODE -ne 0) { throw "Inno Setup compilation failed." }

$VersionedSetup = Join-Path $DistDir "TwitchStreamQueuePC-Setup-$Version$archSuffix.exe"
$LatestSetup = Join-Path $DistDir "TwitchStreamQueuePC-Setup$archSuffix.exe"
Copy-Item $VersionedSetup $LatestSetup -Force

$Hash = (Get-FileHash $VersionedSetup -Algorithm SHA256).Hash.ToLower()
"$Hash  TwitchStreamQueuePC-Setup-$Version$archSuffix.exe" | Out-File "$VersionedSetup.sha256" -Encoding ascii

Write-Host "Installer built: $VersionedSetup" -ForegroundColor Green
Write-Host "Versionless copy: $LatestSetup" -ForegroundColor Green
Write-Host "SHA256: $Hash" -ForegroundColor Yellow
