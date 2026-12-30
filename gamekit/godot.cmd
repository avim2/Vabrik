@echo off
rem The Godot of the game kit, with its output in the window or pipe that started it.
"%~dp0.toolchain\godot-4.8\Godot_v4.8-stable_win64_console.exe" %*
exit /b %errorlevel%
