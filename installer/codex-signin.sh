#!/bin/bash
# Sign in the Codex CLI that Vabrik uses. Its settings and sign-in live in state/codex, apart from any other copy of Codex.
# Vabrik works with a ChatGPT plan only: choose "Sign in with ChatGPT" (it opens in your browser), never an API key.
here="$(cd "$(dirname "$(readlink -f "$0")")" && pwd)"
export CODEX_HOME="$here/state/codex"
stay() { [ -t 0 ] && read -r -p "Press Enter to close this window. " _; exit "$1"; }
p="$here/runtime/codex/node_modules/@openai/codex-linux-x64/vendor/x86_64-unknown-linux-musl/bin/codex"
if [ ! -x "$p" ]; then
  echo "Codex is not on this PC yet. Press \"Get Codex and sign in\" in Vabrik, or type: vabrik box sign-in codex"
  stay 1
fi
mkdir -p -m 700 "$CODEX_HOME"
"$p" login || stay 1
