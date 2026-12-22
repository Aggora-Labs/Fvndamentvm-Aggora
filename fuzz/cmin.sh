#!/bin/bash
# Story 16.13 (T6): shrink the grown corpus of each target to the inputs that add coverage beyond the generated seeds (libFuzzer's own merge, which is what
# `cargo fuzz cmin` calls), so the committed corpora stay small (at most 2 MiB in all). Usage: bash fuzz/cmin.sh [target ...]. Needs the targets built (fuzz/run.sh builds). CORPUS_CAP (bytes per target, default 49152) is the budget that keeps all corpora under 2 MiB. Story 16.34: FUZZ_CORPUS_ROOT=dir minimises <dir>/<target>/ (the night tier's persistent corpus, outside the tracked tree) instead; there CORPUS_CAP is the caller's.
set -eu
HERE="$(cd "$(dirname "$0")" && pwd)"
BIN_DIR="$HERE/fuzz/target/x86_64-unknown-linux-gnu/release"
mapfile -t ROWS < <(grep -v '^#' "$HERE/targets.tsv" | grep -v '^[[:space:]]*$')
for row in "${ROWS[@]}"; do
  IFS=$'\t' read -r name max_len _ _ <<< "$row"
  if [ "$#" -gt 0 ]; then case " $* " in *" $name "*) ;; *) continue ;; esac; fi
  corpus="${FUZZ_CORPUS_ROOT:-$HERE/fuzz/corpus}/$name"; seeds="$HERE/seeds/$name"
  [ -d "$corpus" ] && [ -n "$(ls -A "$corpus")" ] || continue
  tmp="$(mktemp -d)"
  "$BIN_DIR/$name" -merge=1 "$tmp" "$seeds" "$corpus" -max_len="$max_len" -rss_limit_mb=2048 >/dev/null 2>&1 || { echo "cmin $name: libFuzzer merge failed; corpus left untouched" >&2; rm -rf "$tmp"; exit 1; }
  [ -n "$(ls -A "$tmp")" ] || { echo "cmin $name: merge produced nothing; corpus left untouched" >&2; rm -rf "$tmp"; exit 1; }
  # Keep from the merge only what is not a byte-for-byte copy of a seed.
  for s in "$seeds"/*; do [ -f "$s" ] || continue; h="$(sha1sum "$s" | cut -d' ' -f1)"; rm -f "$tmp/$h"; done
  # The committed corpora stay under 2 MiB in all (tests/structure.rs): keep the smallest inputs of the merge up to CORPUS_CAP bytes per target (default 48 KiB x 36 targets = 1,728 KiB, under the budget with the seeds and artifacts).
  total=0
  for f in $(ls -S -r "$tmp"); do
    sz="$(stat -c %s "$tmp/$f")"
    if [ $((total + sz)) -gt "${CORPUS_CAP:-49152}" ]; then rm -f "$tmp/$f"; else total=$((total + sz)); fi
  done
  before="$(ls "$corpus" | wc -l)"
  rm -rf "$corpus"; mkdir -p "$corpus"; mv "$tmp"/* "$corpus"/ 2>/dev/null || true; rmdir "$tmp" 2>/dev/null || rm -rf "$tmp"
  echo "cmin $name: $before -> $(ls "$corpus" | wc -l) files, $(du -sb "$corpus" | cut -f1) bytes"
done
