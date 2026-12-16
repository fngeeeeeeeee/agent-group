#!/usr/bin/env bash
# 分段并行下载 agy.exe（单连接被限速到 ~25KB/s，多连接能叠加）
set -u

URL="https://storage.googleapis.com/antigravity-public/antigravity-cli/1.5.27-6126849739325440/windows-x64/cli_windows_x64.exe"
SIZE=285342472
SHA512="de9b1eb9e7d32996152a3432ad3a6eadce4ca29ee60356e002a6d16849ffc15976bc8b3455d2289b2b661ec31c35e7ad7efb8cd58ecd495df73499493cdd0b39"
N=24

OUT="${LOCALAPPDATA:?Missing LOCALAPPDATA}/antigravity/staging"
PARTS="$OUT/parts"
rm -rf "$PARTS"
mkdir -p "$PARTS"

SEG=$(( (SIZE + N - 1) / N ))
pids=()
for i in $(seq 0 $((N - 1))); do
  s=$(( i * SEG ))
  e=$(( s + SEG - 1 ))
  [ "$e" -ge "$SIZE" ] && e=$(( SIZE - 1 ))
  f=$(printf "%s/p%03d" "$PARTS" "$i")
  ( curl -4 -sS --retry 6 --retry-delay 3 --range "$s-$e" -o "$f" "$URL" ) &
  pids+=($!)
done
for p in "${pids[@]}"; do wait "$p"; done

echo "--- 下载完成，拼接 ---"
cat "$PARTS"/p* > "$OUT/agy.exe"
got=$(stat -c %s "$OUT/agy.exe")
echo "size=$got expect=$SIZE"

if command -v sha512sum >/dev/null 2>&1; then
  sum=$(sha512sum "$OUT/agy.exe" | cut -d' ' -f1)
else
  sum=$(powershell -NoProfile -Command "(Get-FileHash -Algorithm SHA512 '$OUT/agy.exe').Hash.ToLower()" | tr -d '\r')
fi
echo "sha512=$sum"
if [ "$sum" = "$SHA512" ]; then
  echo "CHECKSUM OK"
  rm -rf "$PARTS"
else
  echo "CHECKSUM MISMATCH"
  exit 1
fi
