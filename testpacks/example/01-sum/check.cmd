@echo off
rem passes when answer.txt holds exactly the line 42 (either line ending)
if not exist answer.txt (echo answer.txt is missing & exit /b 1)
powershell -NoProfile -NonInteractive -Command "if ((Get-Content -Raw answer.txt).Trim() -eq '42') { exit 0 } else { exit 1 }" || (echo answer.txt does not hold 42 & exit /b 1)
echo ok
exit /b 0
