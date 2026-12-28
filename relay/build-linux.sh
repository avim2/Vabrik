#!/bin/bash
# Builds the relay for a Linux server as one static file, in Kali (WSL), from the crates the Windows build already has:
#   wsl -d kali-linux -u root -- bash /mnt/d/Vabrik/desk/relay/build-linux.sh [cargo arguments, default: build --release]
# Output: relay/out/od-relay (x86_64, needs nothing on the server) beside install.sh.
set -eu
cd "$(dirname "$0")"
export CARGO_TARGET_DIR=/root/od-relay-target RUSTFLAGS="-C target-feature=+crt-static"
reg=$(echo /mnt/d/Vabrik/runtime/rust/cargo/registry/cache/index.crates.io-*)
v=/root/od-relay-vendor
if [ ! -d "$v" ]; then
  mkdir -p "$v"
  python3 - "$reg" "$v" Cargo.lock <<'EOF'
import sys,tarfile,json,re,os,hashlib
reg,out,lock=sys.argv[1:]
for name,ver,sha in re.findall(r'name = "([^"]+)"\nversion = "([^"]+)"\nsource = "[^"]+"\nchecksum = "([^"]+)"',open(lock).read()):
    f=f"{reg}/{name}-{ver}.crate"
    if not os.path.exists(f):
        print("not cached (not needed on Linux):",name,ver); continue
    b=open(f,'rb').read()
    assert hashlib.sha256(b).hexdigest()==sha,name
    tarfile.open(f).extractall(out,filter='data')
    json.dump({"files":{},"package":sha},open(f"{out}/{name}-{ver}/.cargo-checksum.json","w"))
EOF
fi
cfg=(--config 'source.crates-io.replace-with="vendored"' --config "source.vendored.directory=\"$v\"")
if [ $# -gt 0 ]; then exec cargo "${cfg[@]}" "$@" --offline --target x86_64-unknown-linux-gnu; fi
cargo "${cfg[@]}" build --release --offline --target x86_64-unknown-linux-gnu
mkdir -p out && cp "$CARGO_TARGET_DIR/x86_64-unknown-linux-gnu/release/od-relay" deploy/install.sh out/
ls -l out; file out/od-relay
