#!/bin/sh
# One volume, start to finish: download both editions, unpack the page pictures, build pairs, then delete downloads and pictures.
# usage: sh scripts/build_volume.sh N [fetch|build|clean]   (default: all three). Resumable (see build_blackjack_pairs.py).
# Two halves are built side by side (1 thread each): pairs_bj_vN.jsonl (pages 0-104) and pairs_bj_vNb.jsonl (105-).
# Volume 2 PDF pages 11-42 are held out and skipped inside the builder.
cd "$(dirname "$0")/.." || exit 1
export INKREEL_TRANSLATE_ASSETS="$PWD/../01/assets"
v=$1; step=${2:-all}; n=$(printf %03d "$v"); d=data/bj$v; mkdir -p $d/pages $d/cache $d/dl
if [ $step = fetch ] || [ $step = all ]; then
  if [ ! -f $d/pages/.done ]; then
    free=$(df -Pm . | awk 'NR==2{print $4}'); [ "$free" -lt 6000 ] && { echo "under 6 GB free: not downloading volume $v"; exit 2; }
    for z in ${n}bj enbj${n}; do
      case $z in en*) side=en;; *) side=ja;; esac
      curl -sfL -m 1800 -o $d/dl/$z.zip https://densho810.com/free/dl/$z.zip || { echo "download failed $z"; exit 3; }
      (cd $d/dl && python3 -I -c "import zipfile,sys;z=zipfile.ZipFile(sys.argv[1]);[open(sys.argv[2],'wb').write(z.read(n)) for n in z.namelist() if n.lower().endswith('.pdf')][:1]" $z.zip $z.pdf) && rm -f $d/dl/$z.zip
      pdfimages -j $d/dl/$z.pdf $d/pages/$side || { echo "pdfimages failed $z"; exit 4; }
      rm -f $d/dl/$z.pdf
    done
    touch $d/pages/.done; echo "fetched volume $v: $(ls $d/pages | wc -l) pictures"
  fi
fi
if [ $step = build ] || [ $step = all ]; then
  B="nice -n 5 venv/bin/python scripts/build_blackjack_pairs.py --ja $d/pages --en $d/pages --volume $v --read-cache $d/cache --helper scripts/_helper_snapshot.py --vocab data/en_vocab.txt --threads 1"
  $B --out data/pairs_bj_v$v.jsonl --pages 0-104 > logs/build_v${v}a.log 2>&1 & pa=$!
  $B --out data/pairs_bj_v${v}b.jsonl --pages 105-999 > logs/build_v${v}b.log 2>&1 & pb=$!
  wait $pa && wait $pb && touch $d/built.done
fi
if [ $step = clean ] || [ $step = all ]; then
  [ -f $d/built.done ] && rm -rf $d/pages $d/dl && echo "cleaned volume $v (kept $d/cache: the Japanese readings)"
fi
