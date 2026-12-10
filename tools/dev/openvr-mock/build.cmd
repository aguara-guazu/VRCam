@echo off
rem Builds the simulated SteamVR. Needs the C++ tools of Visual Studio.
rem Usage: build.cmd FOLDER_WITH_openvr_capi.h OUTPUT_FOLDER
setlocal
if "%~2"=="" (
  echo Usage: build.cmd FOLDER_WITH_openvr_capi.h OUTPUT_FOLDER
  exit /b 2
)
set "VSWHERE=%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe"
for /f "usebackq delims=" %%i in (`"%VSWHERE%" -latest -products * -property installationPath`) do set "VSDIR=%%i"
if not defined VSDIR (
  echo The Visual Studio tools were not found.
  exit /b 1
)
call "%VSDIR%\VC\Auxiliary\Build\vcvars64.bat" >nul 2>&1 || exit /b 1
if not exist "%~2" mkdir "%~2"
cl /nologo /W3 /utf-8 /LD /I "%~1" "%~dp0openvr_mock.c" /Fo"%~2\\" /Fe"%~2\openvr_api.dll" || exit /b 1
echo %~2\openvr_api.dll
