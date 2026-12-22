#!/usr/bin/env bash
# Story 16.12 (T4): a small REAL filesystem for the storage fault tests' tier (b), where a full disk is a genuine ENOSPC.
#
#   testnet/scripts/make_fault_fs.sh create  <dir>   # an 8 MB ext4 image, loop-mounted at <dir>, owned by the caller
#   testnet/scripts/make_fault_fs.sh destroy <dir>   # unmount and remove the image
#
# Needs `sudo` (mount, losetup). If `sudo -n true` fails, this prints one line and exits 2: tier (b) is then NOT run, and the story's
# Auto Run Result says so by name (tier (a), RLIMIT_FSIZE on the build disk, is what closes the story).
# Then:  export AGC_FAULT_FS_DIR=<dir>
#        cd node && LIBRARY_PATH=... cargo test --release -p tari_core --lib -- --test-threads=1 story_16_12
set -euo pipefail

usage() { echo "usage: $0 create|destroy <dir>" >&2; exit 2; }
[ $# -eq 2 ] || usage
action="$1"; dir="$2"
image="${dir%/}.img"

if ! sudo -n true 2>/dev/null; then
  echo "make_fault_fs.sh: sudo needs a password here, so tier (b) (a real ENOSPC) cannot be set up; tier (a) still runs" >&2
  exit 2
fi

case "$action" in
  create)
    [ ! -e "$image" ] || { echo "make_fault_fs.sh: $image already exists; run destroy first" >&2; exit 2; }
    mkdir -p "$dir"
    dd if=/dev/zero of="$image" bs=1M count=8 status=none
    mke2fs -q -t ext4 -F "$image"
    sudo mount -o loop "$image" "$dir"
    sudo chown "$(id -u):$(id -g)" "$dir"
    echo "export AGC_FAULT_FS_DIR=$dir"
    ;;
  destroy)
    if mountpoint -q "$dir" 2>/dev/null; then sudo umount "$dir"; fi
    rm -f "$image"
    rmdir "$dir" 2>/dev/null || true
    ;;
  *) usage ;;
esac
