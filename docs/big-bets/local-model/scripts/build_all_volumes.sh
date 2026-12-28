#!/bin/sh
# Pairs from every volume of "Give My Regards to Black Jack" except vol. 2 PDF pages 11-42 (held out; the builder skips them).
# Resumable: downloads, page pictures, Japanese readings (data/bjN/cache) and finished pages (pairs_bj_vN.jsonl.done) are kept.
# usage: sh scripts/build_all_volumes.sh [volumes, default "1 3 4 5 6 7 8 9 10 11 12 13 2"]   (run from jobs/01-local; 1 thread unless THREADS is set)
cd "$(dirname "$0")/.." || exit 1
export INKREEL_TRANSLATE_ASSETS="$PWD/../01/assets"
for v in ${*:-1 3 4 5 6 7 8 9 10 11 12 13 2}; do
  free=$(df -Pm . | awk "NR==2{print \$4}"); [ "$free" -lt 6000 ] && [ ! -f data/bj$v/pages/.done ] && { echo "under 6 GB free: not downloading volume $v (each needs about 1.6 GB while unpacking)"; continue; }
  n=$(printf %03d "$v"); d=data/bj$v; mkdir -p $d/pages $d/cache $d/dl
  if [ ! -f $d/pages/.done ]; then
    for side in ja en; do
      if [ $side = ja ]; then z=${n}bj; else z=enbj${n}; fi
      pdf=$d/dl/$z.pdf
      [ "$v" = 1 ] && [ -f ../../work/translate/dl/$side/$z.pdf ] && pdf=../../work/translate/dl/$side/$z.pdf
      if [ ! -f "$pdf" ]; then
        curl -sfL -m 1800 -o $d/dl/$z.zip https://densho810.com/free/dl/$z.zip || { echo "download failed $z"; continue 2; }
        (cd $d/dl && python3 -I -c "import zipfile,sys;z=zipfile.ZipFile(sys.argv[1]);[open(sys.argv[2],'wb').write(z.read(n)) for n in z.namelist() if n.lower().endswith('.pdf')][:1]" $z.zip $z.pdf) && rm -f $d/dl/$z.zip
      fi
      pdfimages -j "$pdf" $d/pages/$side || { echo "pdfimages failed $z"; continue 2; }
    done
    touch $d/pages/.done
  fi
  nice -n 5 venv/bin/python scripts/build_blackjack_pairs.py --ja $d/pages --en $d/pages --volume $v --out data/pairs_bj_v$v.jsonl \
     --read-cache $d/cache --helper scripts/_helper_snapshot.py --vocab data/en_vocab.txt --threads ${THREADS:-1} || echo "builder failed vol $v"
done
