@echo off
rem passes when NOTES.md starts with the heading "# Notes"
if not exist NOTES.md (echo NOTES.md is missing & exit /b 1)
findstr /b /c:"# Notes" NOTES.md >nul || (echo NOTES.md has no "# Notes" heading & exit /b 1)
echo ok
exit /b 0