#!/bin/bash
set -eu
tmp=$(mktemp -d)
export GSK_RENDERER=cairo NIBMD_TRACE=1 NVIM_LOG_FILE=$tmp/log XDG_RUNTIME_DIR=$tmp GDK_BACKEND=broadway BROADWAY_DISPLAY=:39
gtk4-broadwayd -a 127.0.0.1 :39 &
server=$!
trap 'kill "$server" 2>/dev/null || true' EXIT
sleep .3
cat > "$tmp/nvim" <<'SCRIPT'
#!/bin/bash
if [[ -z ${NIBMD_SYSTEM:-} ]]; then set -- --clean "$@"; fi
exec /usr/bin/nvim --listen "$XDG_RUNTIME_DIR/socket" "$@"
SCRIPT
chmod +x "$tmp/nvim"
printf '# Café\n\nBring **two** lenses.\n' > "$tmp/doc.md"
PATH="$tmp:$PATH" timeout 18 target/debug/nibmd "$tmp/doc.md" 2>"$tmp/trace" &
app=$!
sleep 2
send(){ nvim --server "$tmp/socket" --remote-send "$1"; sleep .25; }
state(){ tail -1 "$tmp/trace" | grep -Fx "$1"; }
state 'NORMAL preview=true'
send '0wve'
state 'VISUAL preview=true'
send 'y'
state 'NORMAL preview=true'
grep -Fx 'copied 5 bytes' "$tmp/trace"
send 'V'
state 'VISUAL preview=true'
send 'y'
grep -Fx 'copied 8 bytes' "$tmp/trace"
send '<C-v>jj'
state 'VISUAL preview=true'
send '<Esc>'
state 'NORMAL preview=true'
send 'y'
send 'y'
grep -Fx 'copied 22 bytes' "$tmp/trace"
for key in i o : a R c /; do
  send "$key"
  state 'NORMAL preview=false'
  send '<Esc>'
  state 'NORMAL preview=true'
done
send 'ii'
state 'INSERT preview=false'
send '<Esc>'
state 'NORMAL preview=false'
send '3G0wllciwthree'
send '<Esc>:w<CR>'
grep -F '**three**' "$tmp/doc.md"
send '<Esc>'
state 'NORMAL preview=true'
send 'iu:w<CR>'
send ':NibClose<CR>'
wait "$app"
grep -F '**two**' "$tmp/doc.md"
grep -q 'INSERT preview=false' "$tmp/trace"
! grep -E 'CRITICAL|panicked' "$tmp/trace"
awk '/INSERT preview=false/{edited=1} edited && /NORMAL preview=true/{ok=1} END{exit !ok}' "$tmp/trace"
