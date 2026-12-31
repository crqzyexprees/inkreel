#!/bin/sh
# Phone sync in the real app, both ways round, on an invisible virtual display:
#   dev/phone-e2e/run.sh <empty work folder>
# Story 1: Profile A has a Library and "Inkreel is the server"; a stand-in phone (Komikku's sync,
# crates/core/examples/komikku_bridge.rs) syncs over HTTP, reads a page, adds a manga from a
# Source A hasn't installed, syncs; A bookmarks; the phone syncs again. B takes it all through
# the folder. Story 2: the same with "My own server" (webdav.py here). Shots in <work>/shots,
# outcomes in <work>/session.log. Needs a debug build of the app and the example:
#   cargo build -p inkreel && cargo build -p inkreel-core --example komikku_bridge
set -e
E=$(realpath "$1"); R=$(cd "$(dirname "$0")/../.." && pwd)
T=${CARGO_TARGET_DIR:-$R/target}/debug
mkdir -p "$E/bin" "$E/shots" "$E/F" "$E/dav"
cp "$T/inkreel" "$T/examples/komikku_bridge" "$R/dev/phone-e2e/webdav.py" "$E/bin/"
B=$E/bin/komikku_bridge
$B new-phone "$E/lib.tachibk" 2 3; $B new-phone "$E/phone.tachibk" 0 0; cp "$E/phone.tachibk" "$E/phone2.tachibk"
KEY=$(python3 -c "import secrets;print(secrets.token_hex(32))")
REPO=https://github.com/keiyoushi/extensions/raw/repo/index.pb
DEX=2499283573021220255
cat > "$E/run-app.sh" <<EOF
#!/bin/sh
cd "$R"
INKREEL_ENGINE=slim INKREEL_ENGINE_JAR="$R/engine/dist/inkreel-engine.jar" INKREEL_DATA_DIR=\$1 INKREEL_AUTOPILOT=\$2 RUST_LOG=info "$E/bin/inkreel" > \$3 2>&1
EOF
cat > "$E/a.txt" <<EOF
create A $E/lib.tachibk
waitfor question
waitfor runner
nav extensions
wait 2
add-repo $REPO
wait 15
sync-folder $E/F
sync-key $KEY
phone serve
settings-scroll end
wait 1
shot $E/shots/a1-serve.png
wait 14
nav library
wait 10
shot $E/shots/a2-library.png
open Manga 0
wait 2
shot $E/shots/a3-manga.png
chapter-bookmark 0
wait 1
shot $E/shots/a4-read-on.png
wait 6
sync-now
wait 2
quit
EOF
cat > "$E/b.txt" <<EOF
create B
wait 2
sync-folder $E/F
sync-key $KEY
sync-now
nav library
wait 3
shot $E/shots/b1-library.png
open Manga 0
wait 2
shot $E/shots/b2-manga.png
quit
EOF
cat > "$E/c.txt" <<EOF
create A2 $E/lib.tachibk
waitfor question
waitfor runner
nav extensions
wait 2
add-repo $REPO
wait 15
phone dav
set phone_dav_url=http://127.0.0.1:47900/
set phone_dav_user=reader
set phone_dav_pass=words
sync-now
settings-scroll end
wait 1
shot $E/shots/c0-preview.png
phone-go
nav home
nav settings
settings-scroll end
wait 1
shot $E/shots/c1-dav.png
wait 10
sync-now
nav library
wait 10
shot $E/shots/c2-library.png
open Manga 0
wait 2
shot $E/shots/c3-manga.png
chapter-bookmark 0
wait 1
sync-now
shot $E/shots/c4-read-on.png
wait 6
quit
EOF
cat > "$E/session.sh" <<EOF
#!/bin/sh
E="$E"; B="$B"
log() { echo "\$*" >> "\$E/session.log"; }
waitshot() { for i in \$(seq 360); do [ -f "\$E/shots/\$1" ] && return 0; sleep 0.5; done; log "no \$1"; return 1; }
show() { for c in 0 1 2; do log "\$1 ch\$c: \$(\$B show "\$2" 0 \$c 2>&1)"; done; }
phone() { log "\$1: \$(\$B phone-webdav "\$2" "\$3" "\$4" "\$5" 2>&1)"; }
story() { # name phone-file url user pass ready-shot done-shot
  waitshot \$6 || return
  phone "\$1 sync 1" "\$2" "\$3" "\$4" "\$5"
  \$B phone-read "\$2" 0 1 7
  \$B phone-add "\$2" $DEX /manga/phone-added "Phone manga from MangaDex"
  phone "\$1 sync 2" "\$2" "\$3" "\$4" "\$5"
  waitshot \$7 && sleep 2
  phone "\$1 sync 3" "\$2" "\$3" "\$4" "\$5"
  show "\$1" "\$2"
}
"\$E/run-app.sh" "\$E/A" "\$E/a.txt" "\$E/a.log" &
app=\$!
waitshot a1-serve.png && set -- \$(\$B login "\$E/A")
story phone "\$E/phone.tachibk" http://127.0.0.1:47821 "\$1" "\$2" a1-serve.png a4-read-on.png
wait \$app; show A "\$E/A"
"\$E/run-app.sh" "\$E/B" "\$E/b.txt" "\$E/b.log"; show B "\$E/B"
python3 -I "\$E/bin/webdav.py" "\$E/dav" 47900 "\$E/dav.log" &
dav=\$!
"\$E/run-app.sh" "\$E/C" "\$E/c.txt" "\$E/c.log" &
app=\$!
story phone2 "\$E/phone2.tachibk" http://127.0.0.1:47900 reader words c1-dav.png c4-read-on.png
wait \$app; show A2 "\$E/C"
kill \$dav
log SESSION DONE
EOF
chmod +x "$E/run-app.sh" "$E/session.sh"
cd "$E"
env -u WAYLAND_DISPLAY -u DISPLAY dbus-run-session --config-file="$R/dev/test-session-bus.conf" -- \
  kwin_wayland --virtual --xwayland --no-lockscreen --no-global-shortcuts --socket inkreel-phone-e2e \
  --width 1800 --height 1125 --exit-with-session "$E/session.sh" > "$E/kwin.log" 2>&1
cat "$E/session.log"
