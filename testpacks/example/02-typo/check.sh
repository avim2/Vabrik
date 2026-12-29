#!/bin/sh
# passes when greet.txt reads exactly "Hello world" (either line ending)
[ "$(tr -d '\r' < greet.txt)" = "Hello world" ] || { echo 'greet.txt does not read "Hello world"'; exit 1; }
echo ok
