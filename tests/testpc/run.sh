#!/bin/bash
# Runs parts of inside.ps1 on the suite's test PCs, each on its own clean one, at the same time.
#   ./run.sh [rounds] engine drives full pull share crash
# Needs the programs of `cargo test --release --no-run` and `cargo build --release --examples` in target/e2.
cd "$(dirname "$0")/../.." || exit 1
root=$PWD; pcs="$root/../Security/testpc"; built=$root/target/e2/release; out=$root/local/testpc; mkdir -p "$out"
rounds=12; case "$1" in [0-9]*) rounds=$1; shift;; esac
lib=$(ls -t "$built"/deps/hikyaku-*.exe | while read -r f; do timeout 20 "$f" --list 2>/dev/null | grep -q originals_go_only && echo "$f" && break; done)
[ -n "$lib" ] && [ -f "$built/examples/torture.exe" ] || { echo "build the test programs first"; exit 1; }
part() {
  local n text; n=$("$pcs/tp.sh" claim "hikyaku-$1" | sed -n 's/^ready: test PC \([0-9]\).*/\1/p'); [ -n "$n" ] || { echo "$1: no test PC"; return; }
  local to="$pcs/slots/$n/files"; mkdir -p "$to"
  cp "$lib" "$to/lib.exe"; cp "$built/examples/torture.exe" "$built/examples/trial.exe" "$root/tests/testpc/inside.ps1" "$to/"
  ask() { SB_SLOT=$n "$pcs/../sandbox/sb.sh" "$1" "$2"; }
  ask 'for ($i = 0; $i -lt 100 -and -not (Test-Path C:\mine\inside.ps1); $i++) { Start-Sleep -m 200 }; Get-ChildItem C:\mine | % Name' 40 > /dev/null
  if [ "$1" = crash ]; then
    text=$(ask '& C:\mine\inside.ps1 crash1' 240; ask "& C:\\mine\\inside.ps1 crash2 $((RANDOM % 400))" 240; ask '& C:\mine\inside.ps1 crash3' 180)
  else text=$(ask "& C:\\mine\\inside.ps1 $1 $rounds" 900); fi
  "$pcs/tp.sh" release "$n" > /dev/null
  printf '%s\n' "$text" > "$out/$1-$n.txt"; printf '== %s (test PC %s)\n%s\n' "$1" "$n" "$text"
}
for p in "$@"; do part "$p" & sleep .3; done; wait
