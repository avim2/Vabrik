#!/bin/sh
# Puts the relay on a small Linux server (systemd; Ubuntu or Debian). Run as root in the folder with od-relay:
#   sh install.sh <the server's name or address> [port, 443 by default]
# Prints the setup line for Vabrik (My PCs, "Your relay"). Running it again updates the program and keeps the setup.
set -eu
host="${1:?usage: sh install.sh <server name or address> [port]}"
port="${2:-443}"
here="$(cd "$(dirname "$0")" && pwd)"
id odrelay >/dev/null 2>&1 || useradd --system --home-dir /var/lib/od-relay --shell /usr/sbin/nologin odrelay
install -d -o odrelay -g odrelay -m 0700 /var/lib/od-relay
install -m 0755 "$here/od-relay" /usr/local/bin/od-relay
cat > /etc/systemd/system/od-relay.service <<'EOF'
[Unit]
Description=Vabrik relay (forwards encrypted streams between the owner's devices)
After=network-online.target
Wants=network-online.target

[Service]
User=odrelay
ExecStart=/usr/local/bin/od-relay run
Restart=always
RestartSec=2
AmbientCapabilities=CAP_NET_BIND_SERVICE
CapabilityBoundingSet=CAP_NET_BIND_SERVICE
NoNewPrivileges=yes
ProtectSystem=strict
ProtectHome=yes
PrivateTmp=yes
PrivateDevices=yes
ProtectKernelTunables=yes
ProtectKernelModules=yes
ProtectControlGroups=yes
RestrictAddressFamilies=AF_INET AF_INET6 AF_UNIX
RestrictNamespaces=yes
LockPersonality=yes
MemoryDenyWriteExecute=yes
SystemCallArchitectures=native
LimitNOFILE=4096
MemoryMax=256M
TasksMax=600

[Install]
WantedBy=multi-user.target
EOF
[ -f /var/lib/od-relay/relay.json ] || runuser -u odrelay -- /usr/local/bin/od-relay setup --host "$host:$port" >/dev/null
if command -v ufw >/dev/null 2>&1 && ufw status | grep -q "Status: active"; then ufw allow "$port/tcp" >/dev/null; fi
systemctl daemon-reload
systemctl enable od-relay >/dev/null 2>&1
systemctl restart od-relay
sleep 1
systemctl is-active od-relay
echo
echo "Paste this line into Vabrik (My PCs, Your relay). It holds the relay's secret: keep it to yourself."
runuser -u odrelay -- /usr/local/bin/od-relay line
