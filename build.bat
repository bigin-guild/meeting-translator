@echo off
rem Builds dist\MeetingTranslator\MeetingTranslator.exe (folder build: starts fast, fewer antivirus false alarms).
cd /d "%~dp0"
set PY=.venv\Scripts\python.exe
if not exist %PY% set PY=python
%PY% -m pip install -q -r requirements.txt -r requirements-dev.txt || goto :error
%PY% tools\make_icon.py || goto :error
%PY% -m PyInstaller --noconfirm --clean --windowed --name MeetingTranslator ^
    --icon assets\app.ico --add-data "assets\app.ico;assets" --hidden-import pystray._win32 ^
    --exclude-module mt.openai_rt app.py || goto :error
copy /y README.md dist\MeetingTranslator\ >nul
echo.
echo Done: dist\MeetingTranslator\MeetingTranslator.exe
echo Copy the whole dist\MeetingTranslator folder to another PC (VB-Cable must be installed there).

rem Installer (optional): needs Inno Setup 6 - winget install JRSoftware.InnoSetup
set ISCC=
for %%P in ("%LOCALAPPDATA%\Programs\Inno Setup 6\ISCC.exe" "%ProgramFiles(x86)%\Inno Setup 6\ISCC.exe" "%ProgramFiles%\Inno Setup 6\ISCC.exe") do if exist %%P set ISCC=%%P
if not defined ISCC (
    echo Inno Setup 6 not found: skipped the installer.
    exit /b 0
)
if "%APP_VERSION%"=="" (%ISCC% /Q installer.iss || goto :error) else (%ISCC% /Q /DMyAppVersion=%APP_VERSION% installer.iss || goto :error)
echo Installer: dist\MeetingTranslator-Setup-*.exe
exit /b 0
:error
echo Build failed.
exit /b 1
