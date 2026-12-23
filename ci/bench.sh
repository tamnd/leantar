#!/bin/bash
# bench.sh CAPTURE OUTBASE SET ROUNDS RESULTS NAME=LEANTAR...
# Throwaway. Alternates the programs in each round, with a new order each
# round. Before each run: the last tree is removed, the disk is synced, the
# page cache is dropped, and the .ltar files are read again, so that each run
# starts as a zan get does right after the download.
set -euo pipefail
cap=$1 outbase=$2 set=$3 rounds=$4 results=$5
shift 5
progs=("$@")
n=${#progs[@]}
ltars=$(python3 -c "
import glob,json,os,sys
for f in sorted(glob.glob(sys.argv[1]+'/*.json')):
  cwd=open(f[:-5]+'.meta').read().split()[0]
  for it in json.load(open(f)):
    f2=it if isinstance(it,str) else it['file']
    print(f2 if os.path.isabs(f2) else os.path.join(cwd,f2))
" "$cap")
for r in $(seq 1 "$rounds"); do
  for k in $(seq 0 $((n - 1))); do
    p=${progs[$(( (k + r - 1) % n ))]}
    name=${p%%=*} bin=${p#*=}
    out=$outbase/run
    rm -rf "$out"
    sync
    echo 3 | sudo tee /proc/sys/vm/drop_caches > /dev/null
    echo "$ltars" | xargs cat > /dev/null
    res=$(python3 ci/replay.py "$cap" "$bin" "$out")
    s0=$(date +%s.%N); sync; s1=$(date +%s.%N)
    printf '%s\t%s\t%s\t%s\t%s\n' "$set" "$r" "$name" "$res" "$(echo "$s1 - $s0" | bc)" | tee -a "$results"
  done
done
rm -rf "$outbase/run"
