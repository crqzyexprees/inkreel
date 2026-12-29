#!/bin/bash
# One stand-in Komikku phone and one Inkreel Profile through a local WebDAV server.
set -e
J=/tmp/claude-0/s/544548556366/scratchpad/big-bets/jobs/08; B=${BIN:-$J/target2/release/examples/komikku_bridge}
W=$J/bridge; rm -rf $W; mkdir -p $W/dav/sync $W/phone $W/pc
python3 $J/webdav.py $W/dav 8765 & SRV=$!; trap "kill $SRV" EXIT; sleep 1
U=http://127.0.0.1:8765/sync/backup.proto
get() { curl -s --noproxy '*' -D $W/h -o $1 $U; grep -i '^etag' $W/h | sed 's/^[^:]*: //;s/\r//'; }
put() { curl -s --noproxy '*' -o /dev/null -w '%{http_code}\n' -X PUT -H "If-Match: $2" --data-binary @$1 $U; }
$B new-phone $W/phone/local 3 5
curl -s --noproxy '*' -o /dev/null -X PUT --data-binary @$W/phone/local $U          # the phone's first upload
E=$(get $W/pc/down); $B inkreel-new $W/pc/data $W/pc/down                            # Inkreel starts from it
echo "== both read chapter 2 of manga 1 while apart: phone to page 5, then Inkreel to page 12"
$B phone-read $W/phone/local 1 2 5; sleep 2; $B inkreel-read $W/pc/data 1 2 12
echo "== Inkreel syncs: GET, bridge, PUT If-Match"
E=$(get $W/pc/down); $B bridge $W/pc/data $W/pc/down $W/pc/up; echo "PUT -> $(put $W/pc/up "$E")"
echo "== phone syncs with Komikku's rule (it had the same chapter at version 1: the tie)"
E=$(get $W/phone/down); $B phone-sync $W/phone/local $W/phone/down $W/phone/up; echo "PUT -> $(put $W/phone/up "$E")"
$B show $W/phone/local 1 2; $B show $W/pc/data 1 2
echo "== second round: Inkreel sees the phone's older place at version 1 and writes version 2; the phone syncs"
E=$(get $W/pc/down); $B bridge $W/pc/data $W/pc/down $W/pc/up; echo "PUT -> $(put $W/pc/up "$E")"
E=$(get $W/phone/down); $B phone-sync $W/phone/local $W/phone/down $W/phone/up; echo "PUT -> $(put $W/phone/up "$E")"
$B show $W/phone/local 1 2; $B show $W/pc/data 1 2
echo "== the phone reads on to page 20; phone syncs; Inkreel syncs"
sleep 2; $B phone-read $W/phone/local 1 2 20
E=$(get $W/phone/down); $B phone-sync $W/phone/local $W/phone/down $W/phone/up; echo "PUT -> $(put $W/phone/up "$E")"
E=$(get $W/pc/down); $B bridge $W/pc/data $W/pc/down $W/pc/up; echo "PUT -> $(put $W/pc/up "$E")"
$B show $W/phone/local 1 2; $B show $W/pc/data 1 2
echo "== a stale upload is refused: PUT with an old ETag -> $(put $W/pc/up '"old"')"
