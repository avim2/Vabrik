#!/bin/bash
# Sign in the Claude Code that Vabrik uses. Its settings and sign-in live in state/claude, apart from any other copy of Claude.
# Anthropic's own program does it: it opens the sign-in in your browser. Vabrik reads nothing of it.
here="$(cd "$(dirname "$(readlink -f "$0")")" && pwd)"
# (one more account: Vabrik names its folder, claude- and six letters or digits. Any other word is not taken)
who="${1:-claude}"
[[ "$who" =~ ^claude(-[0-9a-f]{6})?$ ]] || exit 1
export CLAUDE_CONFIG_DIR="$here/state/$who"
export PATH="$here/runtime/node/bin:$PATH"
# (Vabrik updates this copy itself, on its Updates page)
export DISABLE_AUTOUPDATER=1
stay() { [ -t 0 ] && read -r -p "Press Enter to close this window. " _; exit "$1"; }
# (the three places where the package may hold the program, in the order in which Vabrik looks)
at="$here/runtime/claude/node_modules/@anthropic-ai"
for p in "$at/claude-code/node_modules/@anthropic-ai/claude-code-linux-x64/claude" "$at/claude-code-linux-x64/claude" "$at/claude-code/bin/claude"; do
  [ -x "$p" ] && break
  p=
done
if [ -z "$p" ]; then
  echo "Claude's program is not on this PC yet. Press \"Get Claude and sign in\" in Vabrik, or type: vabrik box sign-in claude"
  stay 1
fi
mkdir -p -m 700 "$CLAUDE_CONFIG_DIR"
echo "Your browser opens for the sign-in. This window closes by itself when it is done."
if ! "$p" auth login; then
  echo
  echo "The sign-in was not finished. The reason stands above; \"Sign in\" in Vabrik starts it again."
  stay 1
fi
