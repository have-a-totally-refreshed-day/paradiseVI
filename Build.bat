@echo off
title Paradise6 - Runtime Builder
rem Double-click to build the Paradise6 Direct3D 12 runtime (d3d12\target\diag\paradisevi.exe).
setlocal
cd /d "%~dp0"
echo.
echo  ==========================================
echo       P A R A D I S E  6  -  Builder
echo  ==========================================
echo.
where cargo >nul 2>nul
if errorlevel 1 (
  echo Rust / Cargo is required to build from source: https://rustup.rs/
  pause
  exit /b 1
)
if not exist "%~dp0d3d12\nvidia-sdk\DLSS\lib\Windows_x86_64\rel\nvngx_dlss.dll" (
  echo NVIDIA DLSS SDK not found yet - fetching via d3d12\Get-NVIDIA-DLSS.cmd ...
  call "%~dp0d3d12\Get-NVIDIA-DLSS.cmd"
)
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0d3d12\scripts\build-nvidia.ps1" %*
set "RC=%ERRORLEVEL%"
echo.
if "%RC%"=="0" (
  echo Build complete. Double-click Launcher.bat to play.
) else (
  echo Build stopped with exit code %RC%. Read the output above.
)
pause
exit /b %RC%
