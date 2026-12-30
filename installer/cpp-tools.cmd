@echo off
rem Blood, in the game kit for Godot, needs Microsoft's C++ build tools. Microsoft's own setup puts them on this PC, through winget.
rem Vabrik only opens this window: you press the key, and you agree to Microsoft's terms or not.
setlocal
title Microsoft's C++ build tools
set "PAGE=https://visualstudio.microsoft.com/visual-cpp-build-tools/"
echo.
echo   Blood needs Microsoft's C++ build tools and the Windows SDK: about 3 GB, from Microsoft.
echo   They are installed for the whole PC, so Windows asks for your permission.
echo   Microsoft's licence terms: https://visualstudio.microsoft.com/license-terms/
echo.
where winget >nul 2>nul
if errorlevel 1 (
  echo   Windows' own installer, winget, is not on this PC. Microsoft's page opens instead:
  echo   get "Build Tools" there, and tick "Desktop development with C++".
  pause
  start "" "%PAGE%"
  exit /b 0
)
choice /c YN /n /m "  Do you agree to these terms, and shall it start? [Y/N] "
if errorlevel 2 exit /b 0
winget install --id Microsoft.VisualStudio.2022.BuildTools -e --source winget --override "--passive --wait --norestart --add Microsoft.VisualStudio.Component.VC.Tools.x86.x64 --add Microsoft.VisualStudio.Component.Windows11SDK.22621"
rem (winget's own error codes are negative numbers: "if errorlevel 1" does not see them)
if not "%errorlevel%"=="0" (
  echo.
  echo   That was not finished. The reason stands above. "Get them" in Vabrik opens this window again,
  echo   and Microsoft's page has the same tools: %PAGE%
  pause
  exit /b 1
)
echo.
echo   Done. Vabrik sees it by itself.
timeout /t 5 >nul
exit /b 0
