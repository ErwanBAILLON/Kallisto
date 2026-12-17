#!/usr/bin/env bash
# Starts the real service binaries with a fake model, sends one user message
# through the brain, checks the journal and the status, then stops everything.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --workspace --quiet
export KALLISTO_HOME="$(mktemp -d)"
export KALLISTO_CLAUDE_CMD="$PWD/scripts/fake-claude.sh"
export KALLISTO_KUBECTL=off
T=target/debug
pids=()
cleanup() { for p in "${pids[@]}"; do kill "$p" 2>/dev/null || true; done; rm -rf "$KALLISTO_HOME"; }
trap cleanup EXIT
for s in policy memory cortex gateway brain; do
  "$T/kallisto-$s" > "$KALLISTO_HOME/$s.log" 2>&1 &
  pids+=($!)
done
for port in 7101 7102 7103 7105 7100; do
  for i in $(seq 1 40); do curl -sf "http://127.0.0.1:$port/healthz" > /dev/null && break || sleep 0.25; done
  curl -sf "http://127.0.0.1:$port/healthz" > /dev/null || { echo "service on $port did not start"; exit 1; }
done
curl -sf -X POST http://127.0.0.1:7100/v1/presence -d '{"present":true,"busy":false}' > /dev/null
echo "event -> $(curl -sf -X POST http://127.0.0.1:7100/v1/events -d '{"kind":"user_message","text":"coucou"}')"
echo "status -> $(curl -sf http://127.0.0.1:7100/v1/status)"
grep -rh "dit: Je suis la." "$KALLISTO_HOME/journal" > /dev/null && echo "journal OK"
echo "restarts file -> $(cat "$KALLISTO_HOME/meta.json")"
