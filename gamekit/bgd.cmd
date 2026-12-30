@echo off
rem The tool of the game kit. Vabrik keeps the kit in runtime\godot-kit, beside the Python that it brings; that one starts it, else one of this PC.
setlocal
set "BGD_PY=%~dp0..\python\python.exe"
if exist "%BGD_PY%" goto found
set "BGD_PY=py"
where py >nul 2>nul || set "BGD_PY=python"
:found
"%BGD_PY%" -X utf8 "%~dp0tool\bgd" %*
exit /b %errorlevel%
