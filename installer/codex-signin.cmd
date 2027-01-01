@echo off
rem Sign in the Codex CLI that Vabrik uses. Its settings and sign-in live in state\codex, apart from any other copy of Codex.
rem Vabrik works with a ChatGPT plan only: choose "Sign in with ChatGPT" (it opens in your browser), never an API key.
set "CODEX_HOME=%~dp0state\codex"
set "CODEX_EXE=%~dp0runtime\codex\node_modules\@openai\codex-win32-x64\vendor\x86_64-pc-windows-msvc\bin\codex.exe"
if not exist "%CODEX_EXE%" (
  echo Codex is not on this PC yet. In Vabrik, press "Get Codex and sign in".
  pause
  exit /b 1
)
if not exist "%CODEX_HOME%" mkdir "%CODEX_HOME%"
"%CODEX_EXE%" login
rem (not "if errorlevel 1": a program that breaks down ends with a number below zero)
if not "%errorlevel%"=="0" pause
