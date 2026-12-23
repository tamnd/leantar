#!/bin/bash
# bench.sh CAPTURE OUTBASE SET ROUNDS TC FORK RESULTS
# Alternates the variants in each round, with a new order each round.
# Before each run: the last tree is removed, the disk is synced, the page
# cache is dropped, and the .ltar files are read again, so that each run
# starts the same as a zan get right after the download.
set -euo pipefail
cap=$1 outbase=$2 set=$3 rounds=$4 tc=$5 fork=$6 results=$7
variants=(tc - a b c d abcd abcde)
n=${#variants[@]}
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
    v=${variants[$(( (k + r - 1) % n ))]}
    out=$outbase/run
    rm -rf "$out"
    sync
    echo 3 | sudo tee /proc/sys/vm/drop_caches > /dev/null
    echo "$ltars" | xargs cat > /dev/null
    if [ "$v" = tc ]; then bin=$tc exp=-; else bin=$fork exp=$v; fi
    res=$(python3 "$(dirname "$0")/replay.py" "$cap" "$bin" "$out" "$exp")
    s0=$(date +%s.%N); sync; s1=$(date +%s.%N)
    syncs=$(echo "$s1 - $s0" | bc)
    printf '%s\t%s\t%s\t%s\t%s\t%s\n' "$set" "$r" "$v" "$res" "$syncs" "$(df -k --output=used "$outbase" | tail -1)" | tee -a "$results"
  done
done
rm -rf "$outbase/run"
