#!/bin/sh
# Story 17.1: install the repository's hooks (idempotent). Run once per clone, on every machine.
set -e
cd "$(git rev-parse --show-toplevel)"
chmod +x toolchain/hooks/*
if [ "$(git config core.hooksPath || true)" = "toolchain/hooks" ]; then
  echo "core.hooksPath is already toolchain/hooks"
else
  git config core.hooksPath toolchain/hooks
  echo "set core.hooksPath = toolchain/hooks (commit-msg guard installed)"
fi
