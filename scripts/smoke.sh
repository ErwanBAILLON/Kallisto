#!/usr/bin/env bash
# Starts the real service binaries with a fake model, sends one user message
# through the brain, checks the journal and the status, then stops everything.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --workspace --quiet
export KALLISTO_HOME="$(mktemp -d)"
EXE=""; case "$(uname -s)" in MINGW*|MSYS*|CYGWIN*) EXE=".exe";; esac
export KALLISTO_CLAUDE_CMD="$PWD/target/debug/fake-claude$EXE"
export KALLISTO_KUBECTL=off
export KALLISTO_ACT=on
export KALLISTO_HANDS=dry
export KALLISTO_FAKE_FOCUS='notepad.exe|notes.txt - Notepad'
export KALLISTO_TOKEN="$(head -c 24 /dev/urandom | od -An -tx1 | tr -d " \n")"
AUTH=(-H "X-Kallisto-Token: $KALLISTO_TOKEN" -H "Content-Type: application/json")
T=target/debug
pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null || true; done; rm -rf "$KALLISTO_HOME"; }
trap cleanup EXIT
for s in policy memory cortex gateway hands brain; do
  "$T/kallisto-$s$EXE" > "$KALLISTO_HOME/$s.log" 2>&1 &
  pids+=($!)
done
for port in 7101 7102 7103 7105 7104 7100; do
  for i in $(seq 1 40); do curl -sf "${AUTH[@]}" "http://127.0.0.1:$port/healthz" > /dev/null && break || sleep 0.25; done
  curl -sf "${AUTH[@]}" "http://127.0.0.1:$port/healthz" > /dev/null || { echo "service on $port did not start"; exit 1; }
done
curl -sf "${AUTH[@]}" -X POST http://127.0.0.1:7100/v1/presence -d '{"present":true,"busy":false}' > /dev/null
echo "event -> $(curl -sf "${AUTH[@]}" -X POST http://127.0.0.1:7100/v1/events -d '{"kind":"user_message","text":"coucou"}')"
echo "status -> $(curl -sf "${AUTH[@]}" http://127.0.0.1:7100/v1/status)"
grep -rh "dit: Je suis la." "$KALLISTO_HOME/journal" > /dev/null && echo "journal OK"
# --- acting: allowed in a harmless window, refused in a private one ---
export KALLISTO_FAKE_ACT=1
kill "${pids[2]}" 2>/dev/null || true; sleep 0.5   # restart only the cortex we started, with a model that acts
"$T/kallisto-cortex$EXE" > "$KALLISTO_HOME/cortex2.log" 2>&1 &
pids+=($!)
for i in $(seq 1 40); do curl -sf "${AUTH[@]}" http://127.0.0.1:7103/healthz > /dev/null && break || sleep 0.25; done
curl -sf "${AUTH[@]}" -X POST http://127.0.0.1:7100/v1/presence -d '{"present":true,"busy":false,"focus":{"app":"notepad.exe","title":"notes.txt - Notepad"}}' > /dev/null
curl -sf "${AUTH[@]}" -X POST http://127.0.0.1:7100/v1/events -d '{"kind":"user_message","text":"ecris"}' > /dev/null
grep -q "dry run): tape 5 caractere" "$KALLISTO_HOME/hands.log" && echo "act in notepad -> performed (dry run)" || { echo "ACT NOT PERFORMED"; exit 1; }
curl -sf "${AUTH[@]}" -X POST http://127.0.0.1:7100/v1/presence -d '{"present":true,"busy":false,"focus":{"app":"KeePassXC.exe","title":"Mes comptes"}}' > /dev/null
curl -sf "${AUTH[@]}" -X POST http://127.0.0.1:7100/v1/events -d '{"kind":"user_message","text":"ecris encore"}' > /dev/null
[ "$(grep -c 'dry run): tape' "$KALLISTO_HOME/hands.log")" = 1 ] && echo "act in a private window -> refused" || { echo "PRIVATE WINDOW WAS TOUCHED"; exit 1; }
grep -rh "refus d'agir" "$KALLISTO_HOME/journal" > /dev/null && echo "refusal journaled OK"
touch "$KALLISTO_HOME/KILL"
curl -sf "${AUTH[@]}" -X POST http://127.0.0.1:7100/v1/presence -d '{"present":true,"busy":false,"focus":{"app":"notepad.exe","title":"notes.txt - Notepad"}}' > /dev/null
curl -sf "${AUTH[@]}" -X POST http://127.0.0.1:7100/v1/events -d '{"kind":"user_message","text":"encore"}' > /dev/null
[ "$(grep -c 'dry run): tape' "$KALLISTO_HOME/hands.log")" = 1 ] && echo "kill file -> hands stay still" || { echo "KILL FILE IGNORED"; exit 1; }
rm -f "$KALLISTO_HOME/KILL"
echo "no-token request -> HTTP $(curl -s -o /dev/null -w '%{http_code}' http://127.0.0.1:7100/v1/status) (401 expected)"
echo "restarts file -> $(cat "$KALLISTO_HOME/meta.json")"
