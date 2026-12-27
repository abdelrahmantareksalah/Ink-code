 @echo off
setlocal
set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"

for /f "usebackq tokens=*" %%i in (`"%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe" -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath 2^>nul`) do (
    set "VSDIR=%%i"
)
if not defined VSDIR (
    if exist "C:\Program Files\Microsoft Visual Studio\18\Community\VC\Auxiliary\Build\vcvars64.bat" (
        set "VSDIR=C:\Program Files\Microsoft Visual Studio\18\Community"
    )
)
if defined VSDIR (
    if exist "%VSDIR%\VC\Auxiliary\Build\vcvars64.bat" (
        call "%VSDIR%\VC\Auxiliary\Build\vcvars64.bat" >nul
    )
)

cargo run --release
