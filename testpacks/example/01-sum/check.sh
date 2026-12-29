#!/bin/sh
# passes when answer.txt holds exactly the line 42 (either line ending)
[ -f answer.txt ] || { echo "answer.txt is missing"; exit 1; }
[ "$(tr -d '[:space:]' < answer.txt)" = 42 ] || { echo "answer.txt does not hold 42"; exit 1; }
echo ok
