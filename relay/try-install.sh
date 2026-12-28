#!/bin/bash
# runs install.sh on this machine's systemd, listening on 127.0.0.1 only, checks the service, runs it twice, removes it all
src="$(cd "$(dirname "$0")" && pwd)"; d=$(mktemp -d); cp $src/out/od-relay $d/; cp $src/out/install.sh $d/
grep -c $'\r' $d/install.sh
sed -i 's#od-relay run$#od-relay run --bind 127.0.0.1#' $d/install.sh; cd $d
sh install.sh 127.0.0.1 47699 > a.txt 2>&1; echo "exit $?"; sed 's#odrelay1/\S*#odrelay1/(hidden)#' a.txt
ss -ltnp | grep 47699; systemctl show od-relay -p User -p ActiveState -p NRestarts; journalctl -u od-relay -n 4 --no-pager -o cat | cut -c1-140
sh install.sh 127.0.0.1 47699 > b.txt 2>&1; [ "$(tail -1 a.txt)" = "$(tail -1 b.txt)" ] && echo "second run keeps the same setup line"
systemctl disable --now od-relay 2>/dev/null; rm -f /etc/systemd/system/od-relay.service /usr/local/bin/od-relay; systemctl daemon-reload; rm -rf /var/lib/od-relay; userdel odrelay; rm -rf $d; id odrelay 2>&1
