<# :
@echo off
setlocal
set "INK_ROOT=%~dp0"
powershell -NoProfile -ExecutionPolicy Bypass -Command "& ([ScriptBlock]::Create((Get-Content -LiteralPath '%~f0' -Raw))) %*"
set "EC=%ERRORLEVEL%"
echo(%* | findstr /i "NoPause" >nul
if errorlevel 1 (
    echo.
    pause
)
exit /b %EC%
#>

param(
    [string]$Version,
    [ValidateSet("", "patch", "minor", "major")]
    [string]$Bump = "",
    [switch]$SkipBuild,
    [switch]$CleanDist,
    [switch]$NoPause
)

$ErrorActionPreference = "Stop"
if ($NoPause) { $env:INK_NO_PAUSE = "1" }
$RootDir = $env:INK_ROOT.TrimEnd('\')
Set-Location $RootDir

function Get-CargoVersion {
    param([string]$CargoTomlPath)
    $content = Get-Content -Path $CargoTomlPath -Raw
    if ($content -match '(?m)^version\s*=\s*"([^"]+)"') {
        return $Matches[1]
    }
    return "0.1.0"
}

function Set-CargoVersion {
    param([string]$CargoTomlPath, [string]$NewVersion)
    $content = Get-Content -Path $CargoTomlPath -Raw
    $updated = [regex]::Replace($content, '(?m)^(version\s*=\s*")[^"]+(")', "`${1}$NewVersion`${2}", 1)
    Set-Content -Path $CargoTomlPath -Value $updated -NoNewline
}

function Step-SemVer {
    param([string]$CurrentVersion, [string]$Part)
    $parts = $CurrentVersion.Split('.')
    if ($parts.Count -ne 3) {
        throw "Cannot bump non-semver version '$CurrentVersion'. Pass -Version explicitly."
    }
    [int]$maj = $parts[0]
    [int]$min = $parts[1]
    [int]$pat = $parts[2]
    switch ($Part) {
        "major" { $maj++; $min = 0; $pat = 0 }
        "minor" { $min++; $pat = 0 }
        "patch" { $pat++ }
    }
    return "$maj.$min.$pat"
}

function Find-Iscc {
    $candidates = @(
        "${env:ProgramFiles(x86)}\Inno Setup 7\ISCC.exe",
        "$env:ProgramFiles\Inno Setup 7\ISCC.exe",
        "${env:LOCALAPPDATA}\Programs\Inno Setup 7\ISCC.exe",
        "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
        "$env:ProgramFiles\Inno Setup 6\ISCC.exe",
        "${env:LOCALAPPDATA}\Programs\Inno Setup 6\ISCC.exe",
        (Join-Path $RootDir ".tools\innosetup\ISCC.exe"),
        (Join-Path (Split-Path $RootDir -Parent) "Foam-code\.tools\innosetup\ISCC.exe")
    )
    foreach ($path in $candidates) {
        if ($path -and (Test-Path $path)) {
            return $path
        }
    }
    $cmd = Get-Command "ISCC.exe" -ErrorAction SilentlyContinue
    if ($cmd) { return $cmd.Source }
    return $null
}

function Install-LocalInnoSetup {
    $toolsDir = Join-Path $RootDir ".tools\innosetup"
    New-Item -ItemType Directory -Force -Path $toolsDir | Out-Null

    $fallbackUrl = "https://github.com/jrsoftware/issrc/releases/download/is-7_1_1/innosetup-7.1.1-x64.exe"
    $installerUrl = $fallbackUrl
    [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
    try {
        $release = Invoke-RestMethod -Uri "https://api.github.com/repos/jrsoftware/issrc/releases/latest" -UseBasicParsing
        $asset = $release.assets | Where-Object { $_.name -match '^innosetup-.*-x64\.exe$' } | Select-Object -First 1
        if ($asset -and $asset.browser_download_url) {
            $installerUrl = $asset.browser_download_url
        }
    } catch {
        Write-Host "GitHub API lookup failed, using fallback Inno Setup URL..." -ForegroundColor Yellow
    }

    $tempInstaller = Join-Path $env:TEMP "innosetup-setup.exe"
    Write-Host "Inno Setup (ISCC.exe) not found. Downloading Inno Setup from $installerUrl..." -ForegroundColor Yellow
    Invoke-WebRequest -Uri $installerUrl -OutFile $tempInstaller -UseBasicParsing

    Write-Host "Installing Inno Setup locally to $toolsDir (no admin required)..." -ForegroundColor Cyan
    $proc = Start-Process -FilePath $tempInstaller -ArgumentList @(
        "/VERYSILENT",
        "/SUPPRESSMSGBOXES",
        "/NORESTART",
        "/CURRENTUSER",
        "/DIR=`"$toolsDir`""
    ) -Wait -PassThru

    if ($proc.ExitCode -ne 0) {
        throw "Inno Setup installation failed with exit code $($proc.ExitCode)."
    }

    Remove-Item $tempInstaller -Force -ErrorAction SilentlyContinue

    $isccPath = Join-Path $toolsDir "ISCC.exe"
    if (-not (Test-Path $isccPath)) {
        throw "Inno Setup installed but ISCC.exe was not found at $isccPath."
    }
    return $isccPath
}

$cargoToml = Join-Path $RootDir "Cargo.toml"
$currentVersion = Get-CargoVersion -CargoTomlPath $cargoToml

if ($Bump) {
    $Version = Step-SemVer -CurrentVersion $currentVersion -Part $Bump
    Write-Host "Bumping Cargo.toml version: $currentVersion -> $Version" -ForegroundColor Cyan
    Set-CargoVersion -CargoTomlPath $cargoToml -NewVersion $Version
} elseif ($Version) {
    if ($Version -ne $currentVersion) {
        Write-Host "Updating Cargo.toml version: $currentVersion -> $Version" -ForegroundColor Cyan
        Set-CargoVersion -CargoTomlPath $cargoToml -NewVersion $Version
    }
} else {
    $existingSetup = Join-Path $RootDir "dist\InkCode-v$currentVersion-win64-Setup.exe"
    Write-Host "Current Cargo.toml version: v$currentVersion" -ForegroundColor Cyan
    if (Test-Path $existingSetup) {
        Write-Host "Existing installer found: dist\InkCode-v$currentVersion-win64-Setup.exe" -ForegroundColor Yellow
    }
    if (-not $NoPause) {
        $reply = Read-Host "Has the version changed? Enter new version (e.g. 0.1.1 or patch/minor/major), or press Enter to keep v$currentVersion"
        $reply = if ($null -ne $reply) { $reply.Trim() } else { "" }
        if ($reply -in @("patch", "minor", "major")) {
            $Version = Step-SemVer -CurrentVersion $currentVersion -Part $reply
            Write-Host "Bumping Cargo.toml version: $currentVersion -> $Version" -ForegroundColor Cyan
            Set-CargoVersion -CargoTomlPath $cargoToml -NewVersion $Version
        } elseif ($reply -ne "") {
            $Version = $reply.TrimStart('v', 'V')
            if ($Version -ne $currentVersion) {
                Write-Host "Updating Cargo.toml version: $currentVersion -> $Version" -ForegroundColor Cyan
                Set-CargoVersion -CargoTomlPath $cargoToml -NewVersion $Version
            }
        } else {
            $Version = $currentVersion
        }
    } else {
        $Version = $currentVersion
    }
}

Write-Host "=== Ink Code Universal Installer Builder (v$Version) ===" -ForegroundColor Cyan

if (-not $SkipBuild) {
    Write-Host "[1/3] Building pen-plotter-g-code-editor v$Version (release)..." -ForegroundColor Cyan
    $cargoBin = Join-Path $env:USERPROFILE ".cargo\bin"
    if ((Test-Path $cargoBin) -and ($env:PATH -notlike "*$cargoBin*")) {
        $env:PATH = "$cargoBin;$env:PATH"
    }
    $vcvars = $null
    if (-not (Get-Command link.exe -ErrorAction SilentlyContinue)) {
        $vswhere = Join-Path ${env:ProgramFiles(x86)} "Microsoft Visual Studio\Installer\vswhere.exe"
        if (Test-Path $vswhere) {
            $vsPath = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath 2>$null
            if ($vsPath) {
                $cand = Join-Path $vsPath "VC\Auxiliary\Build\vcvars64.bat"
                if (Test-Path $cand) { $vcvars = $cand }
            }
        }
        if (-not $vcvars) {
            foreach ($pf in @($env:ProgramFiles, ${env:ProgramFiles(x86)})) {
                if ($pf) {
                    $found = Get-ChildItem -Path (Join-Path $pf "Microsoft Visual Studio") -Filter "vcvars64.bat" -Recurse -ErrorAction SilentlyContinue | Select-Object -First 1
                    if ($found) { $vcvars = $found.FullName; break }
                }
            }
        }
    }
    if ($vcvars) {
        cmd.exe /c "`"$vcvars`" && cargo build --release"
    } else {
        cargo build --release
    }
    if ($LASTEXITCODE -ne 0) {
        throw "cargo build --release failed with exit code $LASTEXITCODE."
    }
} else {
    Write-Host "[1/3] Skipping cargo build (-SkipBuild)." -ForegroundColor Yellow
}

$exePath = Join-Path $RootDir "target\release\pen-plotter-g-code-editor.exe"
if (-not (Test-Path $exePath)) {
    throw "Required file missing: $exePath"
}

$extraFiles = ""
$readmePath = Join-Path $RootDir "README.md"
if (Test-Path $readmePath) {
    $extraFiles += "Source: `"$readmePath`"; DestDir: `"{app}`"; Flags: ignoreversion`r`n"
}
$assetsDir = Join-Path $RootDir "assets"
if ((Test-Path $assetsDir) -and ((Get-ChildItem -Path $assetsDir -File -Recurse | Measure-Object).Count -gt 0)) {
    $extraFiles += "Source: `"$assetsDir\*`"; DestDir: `"{app}\assets`"; Flags: ignoreversion recursesubdirs createallsubdirs`r`n"
}

Write-Host "[2/3] Locating Inno Setup compiler (ISCC.exe)..." -ForegroundColor Cyan
$iscc = Find-Iscc
if (-not $iscc) {
    $iscc = Install-LocalInnoSetup
}
Write-Host "Using ISCC: $iscc" -ForegroundColor Green

$distDir = Join-Path $RootDir "dist"
if ($CleanDist -and (Test-Path $distDir)) {
    Remove-Item (Join-Path $distDir "*.exe") -Force -ErrorAction SilentlyContinue
}
New-Item -ItemType Directory -Force -Path $distDir | Out-Null

$iconIco = Join-Path $RootDir "assets\icon.ico"
$setupIconLine = ""
$shortcutIconAttr = ""
if (Test-Path $iconIco) {
    $setupIconLine = "SetupIconFile=$iconIco"
    $shortcutIconAttr = "; IconFilename: `"{app}\assets\icon.ico`""
}

$tempIss = Join-Path $env:TEMP "ink-code-$Version.iss"
$issContent = @"
[Setup]
AppId={{4E7A91C2-3B18-4D5A-9E62-7F1C8A4B2091}
AppName=Ink Code
AppVersion=$Version
AppPublisher=Ink Code
DefaultDirName={autopf}\InkCode
DefaultGroupName=Ink Code
OutputDir=$distDir
OutputBaseFilename=InkCode-v$Version-win64-Setup
$setupIconLine
Compression=lzma2/ultra64
SolidCompression=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
UninstallDisplayIcon={app}\pen-plotter-g-code-editor.exe
WizardStyle=modern

[Tasks]
Name: "desktopicon"; Description: "Create a &desktop shortcut"; GroupDescription: "Additional shortcuts:"

[Files]
Source: "$exePath"; DestDir: "{app}"; Flags: ignoreversion
$extraFiles
[Icons]
Name: "{group}\Ink Code"; Filename: "{app}\pen-plotter-g-code-editor.exe"; WorkingDir: "{app}"$shortcutIconAttr
Name: "{group}\Uninstall Ink Code"; Filename: "{uninstallexe}"
Name: "{autodesktop}\Ink Code"; Filename: "{app}\pen-plotter-g-code-editor.exe"; WorkingDir: "{app}"$shortcutIconAttr; Tasks: desktopicon

[Run]
Filename: "{app}\pen-plotter-g-code-editor.exe"; Description: "Launch Ink Code"; WorkingDir: "{app}"; Flags: nowait postinstall skipifsilent
"@

Set-Content -Path $tempIss -Value $issContent -Encoding UTF8

try {
    Write-Host "[3/3] Compiling versioned Windows EXE installer..." -ForegroundColor Cyan
    & $iscc $tempIss
    if ($LASTEXITCODE -ne 0) {
        throw "ISCC.exe failed with exit code $LASTEXITCODE."
    }
} finally {
    Remove-Item $tempIss -Force -ErrorAction SilentlyContinue
}

$setupExe = Join-Path $distDir "InkCode-v$Version-win64-Setup.exe"
if (-not (Test-Path $setupExe)) {
    throw "ISCC finished but $setupExe was not found."
}

$sizeMB = [Math]::Round((Get-Item $setupExe).Length / 1MB, 2)
Write-Host "Success! Versioned installer created at: $setupExe ($sizeMB MB)" -ForegroundColor Green
