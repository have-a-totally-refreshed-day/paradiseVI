@echo off
title Paradise6 - Launcher
rem Double-click to open the Paradise6 Launcher desktop app (WebView2 window with HTML UI, auto-detects game files).
setlocal
cd /d "%~dp0"
set "PY="
set "PYW="
for %%V in (3.14 3.13 3.12 3) do (
  if not defined PY (
    py -%%V -c "import sys; sys.exit(0 if sys.version_info >= (3, 12) else 1)" >nul 2>nul && (
      set "PY=py -%%V"
      where pyw >nul 2>nul && set "PYW=pyw -%%V"
    )
  )
)
if not defined PY (
  where python >nul 2>nul && (
    python -c "import sys; sys.exit(0 if sys.version_info >= (3, 12) else 1)" >nul 2>nul && (
      set "PY=python"
      where pythonw >nul 2>nul && set "PYW=pythonw"
    )
  )
)
if not defined PY (
  echo Python 3.12 or newer is needed: https://www.python.org/downloads/
  echo Tick "Add python.exe to PATH" during setup.
  pause
  exit /b 1
)
if /i "%~1"=="--tk" (
  shift
  %PY% -I "%~dp0tools\paradisevi_launcher.py" %*
  exit /b %ERRORLEVEL%
)
if "%~1"=="" if defined PYW (
  start "" %PYW% -I "%~dp0launcher\serve.py"
  exit /b 0
)
%PY% -I "%~dp0launcher\serve.py" %*
set "RC=%ERRORLEVEL%"
if not "%RC%"=="0" pause
exit /b %RC%
