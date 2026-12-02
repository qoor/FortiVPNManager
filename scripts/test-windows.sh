#!/bin/bash
# Builds the Rust tests for Windows on this Mac and runs them on the Windows build PC, so nothing is
# compiled there: the PC's security software holds every new executable for a minute or two on its
# first start, build scripts included. New test executables are copied, started all at once with the
# arguments they run with (the hold is per file and arguments) and an environment that makes them exit
# before any test, then run one by one in their package folder, as cargo would. The runner goes there
# as a file too: sent on the ssh command line, a whole-workspace run passed the Windows limit on its
# length. A run counts only if it reports every program; until then the new ones stay unrecorded, so
# the next run starts them ahead again. The tests' folder there keeps the checksum of the record here
# of what was copied: a folder without the same one gets every program and DLL again. A package folder
# missing there ends the run before any test.
# Usage: scripts/test-windows.sh [cargo test options, such as --package fvm-system-service]
# It runs in this worktree's folder on the PC, kept current by sync-windows.sh, which this runs
# first. Needs: rustup target x86_64-pc-windows-msvc, cargo-xwin, brew llvm, lld, mingw-w64,
# autoconf, automake, libtool and pkgconf.
set -euo pipefail
host=${FVM_WINDOWS_HOST:-notebook}
target=x86_64-pc-windows-msvc
cd "$(git rev-parse --show-toplevel)"
folder=$(scripts/windows-folder.sh)
export PATH="$(brew --prefix)/opt/llvm/bin:$(brew --prefix)/opt/lld/bin:$PATH" XWIN_ACCEPT_LICENSE=1
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

cargo fmt --all --check
cargo xwin clippy --workspace --all-targets --target "$target" -- -D warnings
scripts/sync-windows.sh
cargo xwin test --no-run --target "$target" --message-format=json-render-diagnostics "$@" >"$work/build.json"
python3 -I - "$PWD" "$work/build.json" >"$work/tests" <<'EOF'
import json, os, sys
root = sys.argv[1]
for line in open(sys.argv[2]):
    try:
        m = json.loads(line)
    except ValueError:
        continue
    if m.get("reason") == "compiler-artifact" and m.get("profile", {}).get("test") and m.get("executable"):
        package = os.path.relpath(os.path.dirname(m["manifest_path"]), root).replace("/", "\\")
        print(m["executable"] + "|" + package)
EOF

openconnect=target/$target/openconnect
rm -rf "$openconnect"
zip=$(packaging/openconnect/build.sh windows)
unzip -q "$zip" '*.dll' -d "$openconnect"

# Only files whose content changed since the last copy are sent, and the test executables among them
# started ahead.
state="${XDG_CACHE_HOME:-$HOME/.cache}/fvm-windows-sync/$host-$folder.tests.sha1"
tests_dir="%USERPROFILE%\\src\\FortiVPNManager\\$folder\\.windows-tests"
mark="$tests_dir\\record.sha1"
there=$(ssh "$host" "(if not exist $tests_dir mkdir $tests_dir) & (if exist $mark type $mark)" | tr -d '\r\n')
touch "$state"
{ cut -d'|' -f1 "$work/tests"; printf '%s\n' "$PWD/$openconnect"/*.dll; } | xargs shasum -a 1 | LC_ALL=C sort >"$work/now"
if [ "$there" = "$(shasum -a 1 <"$state" | cut -c1-40)" ]; then
    LC_ALL=C comm -13 "$state" "$work/now" | cut -c43- >"$work/new"
else
    cut -c43- "$work/now" >"$work/new"
fi
if [ -s "$work/new" ]; then
    tr '\n' '\0' <"$work/new" | xargs -0 -I{} scp -q {} "$host:src/FortiVPNManager/$folder/.windows-tests/"
fi
new_names=$(xargs -n1 basename <"$work/new" | paste -sd, -)
runs=$(while IFS='|' read -r exe package; do printf '%s|%s\n' "$(basename "$exe")" "$package"; done <"$work/tests")

cat >"$work/run.ps1" <<EOF
# Progress records ("Preparing modules for first use") would arrive as CLIXML on the error stream.
\$ProgressPreference = 'SilentlyContinue'
\$root = Join-Path \$env:USERPROFILE 'src\\FortiVPNManager\\$folder'
\$new = '$new_names' -split ',' | Where-Object { \$_ }
# @() keeps a single program a list: Windows PowerShell gives one [pscustomobject] no Count.
\$tests = @(@'
$runs
'@ -split "\`n" | Where-Object { \$_.Trim() } | ForEach-Object {
    \$exe, \$package = \$_.Trim() -split '\|'
    [pscustomobject]@{ Name = \$exe; Exe = Join-Path \$root ".windows-tests\\\$exe"; Dir = Join-Path \$root \$package }
})
\$missing = @(\$tests | Where-Object { -not (Test-Path -LiteralPath \$_.Dir -PathType Container) })
if (\$missing.Count) {
    foreach (\$test in \$missing) { "package folder missing: {0}" -f \$test.Dir }
    exit 1
}
\$started = foreach (\$test in \$tests | Where-Object { \$new -contains \$_.Name }) {
    \$start = New-Object System.Diagnostics.ProcessStartInfo \$test.Exe
    \$start.WorkingDirectory = \$test.Dir
    \$start.EnvironmentVariables['RUST_TEST_THREADS'] = '0'
    \$start.UseShellExecute = \$false
    \$start.CreateNoWindow = \$true
    \$start.RedirectStandardError = \$true
    [System.Diagnostics.Process]::Start(\$start)
}
foreach (\$process in \$started) { \$process.WaitForExit() }
\$failed = 0
foreach (\$test in \$tests) {
    Push-Location \$test.Dir
    \$output = & \$test.Exe 2>&1
    \$code = \$LASTEXITCODE
    \$result = \$output | Select-String 'test result:'
    if (\$code -ne 0 -or -not \$result) { \$failed++; \$output }
    if (\$result) { "{0}: {1}" -f \$test.Name, (\$result -join ' ') } else { "{0}: no test result" -f \$test.Name }
    Pop-Location
}
"windows tests: \$(\$tests.Count) programs, \$(\$started.Count) new, \$failed failed"
exit [int](\$failed -gt 0)
EOF
scp -q "$work/run.ps1" "$host:src/FortiVPNManager/$folder/.windows-tests/run.ps1"
code=0
ssh "$host" "powershell -NoProfile -ExecutionPolicy Bypass -File %USERPROFILE%\\src\\FortiVPNManager\\$folder\\.windows-tests\\run.ps1" |
    tee "$work/output" | grep -v '^#< CLIXML\|^<Objs' || code=$?
programs=$(wc -l <"$work/tests" | tr -d ' ')
if ! LC_ALL=C tr -d '\r' <"$work/output" | grep -q "^windows tests: $programs programs, "; then
    echo "test-windows: the run on $host did not report all $programs test programs" >&2
    exit 1
fi
shasum -a 1 <"$work/now" | cut -c1-40 >"$work/mark"
scp -q "$work/mark" "$host:src/FortiVPNManager/$folder/.windows-tests/record.sha1"
mv "$work/now" "$state"
exit $code
