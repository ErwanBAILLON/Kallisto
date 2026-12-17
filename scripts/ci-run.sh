#!/usr/bin/env bash
# Run a command, keep its output, and on failure surface the tail as a GitHub
# annotation (readable through the public API without downloading logs).
# Usage: scripts/ci-run.sh <label> <command...>
label="$1"; shift
out="$(mktemp)"
if "$@" > "$out" 2>&1; then
  tail -n 15 "$out"
  echo "ci-run: $label OK"
else
  code=$?
  tail -n 60 "$out"
  msg="$(tail -c 900 "$out" | tr '\r\n' '  ' | sed 's/%/%25/g')"
  echo "::error title=$label failed (exit $code)::$msg"
  exit "$code"
fi
