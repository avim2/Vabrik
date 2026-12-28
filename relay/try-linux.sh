#!/bin/bash
# starts the built Linux relay on this machine for three seconds: setup, run, is it listening
b="$(cd "$(dirname "$0")" && pwd)/out/od-relay"; d=$(mktemp -d); cp "$b" $d/r; chmod +x $d/r
$d/r setup --host 127.0.0.1:47699 --dir $d/s | cut -c1-24
(timeout 3 $d/r run --bind 127.0.0.1 --dir $d/s 2>&1 | head -5) & sleep 1
ss -ltnp | grep 47699; ls -l $d/s; wait; rm -rf $d
