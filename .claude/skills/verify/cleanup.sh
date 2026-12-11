#!/usr/bin/env bash
# Stop only the processes launch.sh started, then drop scratch state. Evidence in $EVIDENCE is kept.
source "$(dirname "$0")/env.sh"
[ -f "$STATE/pids" ] && while read -r name pid; do pkill -P "$pid" 2>/dev/null; kill "$pid" 2>/dev/null && echo "stopped $name ($pid)"; done <"$STATE/pids"
sleep 1; rm -rf "$STATE"; echo "state removed; evidence kept in $EVIDENCE"
