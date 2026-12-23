#!/bin/sh
# Docker creates a new ./data as root. Hand it to "lx"; a folder that belongs to somebody else keeps
# its owner. The player then runs as the owner of the folder, never as root.
set -e
if [ "$(id -u)" = 0 ]; then
    [ "$(stat -c %u /data)" != 0 ] || chown lx:lx /data 2>/dev/null || true
    uid=$(stat -c %u /data) gid=$(stat -c %g /data)
    [ "$uid" != 0 ] || uid=1000
    [ "$gid" != 0 ] || gid=1000
    # Groups from group_add stay (the sound card), root's own does not.
    groups=$(id -G | tr ' ' '\n' | grep -vx 0 | paste -sd, -) || true
    if [ -n "$groups" ]; then set -- --groups "$groups" -- "$0" "$@"; else set -- --clear-groups -- "$0" "$@"; fi
    exec setpriv --reuid "$uid" --regid "$gid" --no-new-privs "$@"
fi
[ -w /data ] || echo "[lx-music] /data 不可写，歌单和设置不会保存。请检查这个文件夹的权限（当前用户 $(id -u)）。" >&2
exec /usr/local/bin/lx-harness --headless --web --bind 0.0.0.0:19520 "$@"
