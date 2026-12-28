@echo off
rem passes when greet.txt reads exactly "Hello world" (either line ending)
powershell -NoProfile -NonInteractive -Command "if ((Get-Content -Raw greet.txt).Trim() -eq 'Hello world') { exit 0 } else { exit 1 }" || (echo greet.txt does not read "Hello world" & exit /b 1)
echo ok
exit /b 0
