#!/bin/bash
# stock.sh <root-dir>: start the stock engine the way crates/runner does (embedded browser off), print ready time and port
W=/tmp/claude-0/s/544548556366/scratchpad/big-bets/work/engine; R=$1; mkdir -p $R/tmp; P=$((20000+RANDOM%20000)); p=-Dsuwayomi.tachidesk.config.server
S=$(date +%s%N)
DBUS_SESSION_BUS_ADDRESS=disabled: setsid java -XX:+UseSerialGC -XX:TieredStopAtLevel=1 -Xss512k -XX:+AutoCreateSharedArchive -Xmx320m -XX:SharedArchiveFile=$W/stock.jsa -Djava.io.tmpdir=$R/tmp $p.rootDir=$R $p.ip=127.0.0.1 $p.port=$P $p.webUIEnabled=false $p.initialOpenInBrowserEnabled=false $p.systemTrayEnabled=false $p.kcefEnabled=false $p.globalUpdateInterval=0 $p.authMode=none -jar $W/suwa/suwa.jar > $R/log 2>&1 &
PID=$!
until curl -s --noproxy '*' -o /dev/null -m 1 -X POST -H 'content-type: application/json' -d '{"query":"{__typename}"}' http://127.0.0.1:$P/api/graphql; do kill -0 $PID || { tail -5 $R/log; exit 1; }; sleep 0.02; done
echo "stock ready ms: $(( ($(date +%s%N)-S)/1000000 ))"; echo $P > $R/port; echo $PID > $R/pid
