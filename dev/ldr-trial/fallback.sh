#!/bin/bash
# end-to-end fallback measurement with the Inkreel binary on the real book
J=$(cd $(dirname $0)/..; pwd); I=$J/target/release/inkreel; D=$J/data; rm -f $D/bj1.small.cbz $D/bj1.back.cbz
s0=$(sha256sum $D/bj1.cbz | cut -c1-64)
t0=$(date +%s.%N); $I repack $D/bj1.cbz $D/bj1.small.cbz | tee $J/repack.out; t1=$(date +%s.%N)
$I restore $D/bj1.small.cbz $D/bj1.back.cbz | tee -a $J/repack.out; t2=$(date +%s.%N)
s1=$(sha256sum $D/bj1.cbz | cut -c1-64)
python3 -I - $D $J $s0 $s1 $t0 $t1 $t2 <<'PY'
import zipfile,sys,os,json
D,J,s0,s1,t0,t1,t2=sys.argv[1:]
a=zipfile.ZipFile(D+'/bj1.cbz'); b=zipfile.ZipFile(D+'/bj1.back.cbz'); c=zipfile.ZipFile(D+'/bj1.small.cbz')
same=sum(a.read(n)==b.read(n) for n in a.namelist() if n in b.namelist())
r=dict(pages=len(a.namelist()),repacked=sum(n.endswith('.jxl') for n in c.namelist()),restore_identical=same,before=os.path.getsize(D+'/bj1.cbz'),after=os.path.getsize(D+'/bj1.small.cbz'),
 pack_s=float(t1)-float(t0),restore_s=float(t2)-float(t1),original_unchanged=(s0==s1))
json.dump(r,open(J+'/repack.json','w')); print(r)
PY
