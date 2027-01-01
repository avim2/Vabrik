@echo off
rem Sign in the Claude Code that Vabrik uses. Its settings and sign-in live in state\claude, apart from any other copy of Claude.
rem Anthropic's own program does it: it opens the sign-in in your browser. Vabrik reads nothing of it.
setlocal
set "CLAUDE_CONFIG_DIR=%~dp0state\claude"
rem (one more account: Vabrik names its folder, claude- and six letters or digits. Any other word is not taken)
set "WHO=%~1"
if not "%~1"=="" (
  set WHO| findstr /r /x "WHO=claude-[0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f][0-9a-f]" >nul || exit /b 1
  set "CLAUDE_CONFIG_DIR=%~dp0state\%~1"
)
set "PATH=%~dp0runtime\node;%PATH%"
rem Vabrik updates this copy itself (Updates page). Its own updater left it without claude.exe on 2026-12-21.
set "DISABLE_AUTOUPDATER=1"
rem (the three places where the package may hold the program, in the order in which Vabrik looks)
set "P=%~dp0runtime\claude\node_modules\@anthropic-ai"
set "CLAUDE_EXE=%P%\claude-code\node_modules\@anthropic-ai\claude-code-win32-x64\claude.exe"
if not exist "%CLAUDE_EXE%" set "CLAUDE_EXE=%P%\claude-code-win32-x64\claude.exe"
if not exist "%CLAUDE_EXE%" set "CLAUDE_EXE=%P%\claude-code\bin\claude.exe"
if not exist "%CLAUDE_EXE%" (
  echo Claude's program is not on this PC yet. In Vabrik, press "Get Claude and sign in".
  pause
  exit /b 1
)
if not exist "%CLAUDE_CONFIG_DIR%" mkdir "%CLAUDE_CONFIG_DIR%"
echo Your browser opens for the sign-in. This window closes by itself when it is done.
"%CLAUDE_EXE%" auth login
rem (not "if errorlevel 1": a program that breaks down ends with a number below zero)
if not "%errorlevel%"=="0" (
  echo.
  echo The sign-in was not finished. The reason stands above; "Sign in" in Vabrik starts it again.
  pause
  exit /b 1
)
exit /b 0
