#!/bin/bash
# capture.sh PROJECT OUT [MODULE ...]
# Runs `zan cache get [MODULE ...]` in PROJECT with a wrapper in place of the
# toolchain's leantar, and keeps the JSON list that zan gives each leantar
# process in OUT. The build trees of the project are removed first, so the
# get unpacks every file.
set -euo pipefail
project=$1 out=$2
shift 2
real=$(find "${ZAN_CACHE_DIR:-$HOME/.cache/zan}/toolchains-v1" -path '*/bin/leantar' | head -1)
bin=$(dirname "$real")
if [ ! -e "$bin/leantar.real" ]; then
  chmod u+w "$bin"
  mv "$real" "$bin/leantar.real"
  cat > "$real" <<'WRAP'
#!/bin/bash
n=$(date +%s%N).$$
cat > "$LT_CAPTURE/$n.json"
printf '%s %s %s\n' "$PWD" "${RAYON_NUM_THREADS:-}" "$*" > "$LT_CAPTURE/$n.meta"
exec "$(dirname "$0")/leantar.real" "$@" < "$LT_CAPTURE/$n.json"
WRAP
  chmod +x "$real"
fi
echo "toolchain leantar: $bin/leantar.real ($("$bin/leantar.real" --version))"
mkdir -p "$out"
cd "$project"
rm -rf .lake/build .lake/packages/*/.lake/build
LT_CAPTURE=$out zan cache get "$@"
echo "captured $(ls "$out"/*.json | wc -l) leantar runs"
cat "$out"/*.meta | awk '{print $2, $3, $4, $5, $6, $7}' | sort | uniq -c
