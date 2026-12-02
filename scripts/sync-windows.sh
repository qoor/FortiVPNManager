#!/bin/bash
# Copies this worktree to its folder on the Windows build PC, sending only the files whose content
# changed since the last copy to that folder and removing the ones deleted here. Only the files sent
# get a new modification time there, so cargo and dotnet rebuild only what changed, and the build
# makes as few new executables as possible (the PC's security software holds each new one for
# minutes on its first run). The folder there keeps the checksum of the record here of what was sent:
# a folder without the same one, such as one emptied by a reinstall, gets everything again.
# Usage: scripts/sync-windows.sh   (the folder is %USERPROFILE%\src\FortiVPNManager\<name> on the
# PC, with the name scripts/windows-folder.sh gives; the ssh host is "notebook" unless
# FVM_WINDOWS_HOST names another). The first copy to a folder sends everything.
set -euo pipefail
host=${FVM_WINDOWS_HOST:-notebook}
cd "$(git rev-parse --show-toplevel)"
folder=$(scripts/windows-folder.sh)
state_dir="${XDG_CACHE_HOME:-$HOME/.cache}/fvm-windows-sync"
mkdir -p "$state_dir"
sent="$state_dir/$host-$folder.sha1"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

remote="%USERPROFILE%\\src\\FortiVPNManager\\$folder"
mark="$remote\\.windows-sync.sha1"
there=$(ssh "$host" "(if not exist $remote mkdir $remote) & (if exist $mark type $mark)" | tr -d '\r\n')
touch "$sent"

# What is here now: one "sha1  path" line per existing file git tracks or would add.
git ls-files -co --exclude-standard -z |
    while IFS= read -r -d '' f; do [ ! -f "$f" ] || printf '%s\0' "$f"; done |
    xargs -0 shasum -a 1 | LC_ALL=C sort >"$work/now"
if [ "$there" = "$(shasum -a 1 <"$sent" | cut -c1-40)" ]; then
    LC_ALL=C comm -13 "$sent" "$work/now" | cut -c43- >"$work/changed"
else
    cut -c43- "$work/now" >"$work/changed"
fi
cut -c43- "$sent" | LC_ALL=C sort >"$work/before"
cut -c43- "$work/now" | LC_ALL=C sort >"$work/after"
LC_ALL=C comm -23 "$work/before" "$work/after" >"$work/gone"

if [ -s "$work/changed" ]; then
    COPYFILE_DISABLE=1 tar -cf - -T "$work/changed" | ssh "$host" "tar -xmf - -C $remote"
fi
if [ -s "$work/gone" ]; then
    ssh "$host" "powershell -NoProfile -Command \"[Console]::InputEncoding = [Text.Encoding]::UTF8; \$input | ForEach-Object { Remove-Item -LiteralPath (Join-Path \$env:USERPROFILE\\src\\FortiVPNManager\\$folder \$_) -Force -ErrorAction SilentlyContinue }\"" <"$work/gone"
fi
shasum -a 1 <"$work/now" | cut -c1-40 >"$work/mark"
scp -q "$work/mark" "$host:src/FortiVPNManager/$folder/.windows-sync.sha1"
mv "$work/now" "$sent"
echo "sync-windows: $(wc -l <"$work/changed" | tr -d ' ') sent, $(wc -l <"$work/gone" | tr -d ' ') removed ($host:$remote)"
