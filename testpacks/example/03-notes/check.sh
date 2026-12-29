#!/bin/sh
# passes when NOTES.md starts with the heading "# Notes"
[ -f NOTES.md ] || { echo "NOTES.md is missing"; exit 1; }
grep -q '^# Notes' NOTES.md || { echo 'NOTES.md has no "# Notes" heading'; exit 1; }
echo ok
