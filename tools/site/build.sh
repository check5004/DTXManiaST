#!/usr/bin/env bash
# 紹介サイト（GitHub Pages）を _site に組み立てる。ページは site/、画像は README と同じ docs/readme/shots/ から写す。
# 使い方: bash tools/site/build.sh [出力先（既定は _site）]
set -euo pipefail
cd "$(dirname "$0")/../.."
out="${1:-_site}"
rm -rf "$out"
mkdir -p "$out/img"
cp -r site/. "$out/"
# ページから使う画像だけを写す（README の GIF は大きいので、使わないものは入れない）
for name in play.gif practice-menu.jpg result-analysis.jpg drills.jpg special-sounds.jpg; do
  cp "docs/readme/shots/$name" "$out/img/"
  cp "docs/readme/shots/${name%.*}.ja.${name##*.}" "$out/img/"
done
# ページが指している画像と、ほかのページ（"privacy/" のように / で終わるもの）がそろっているか確かめる
missing=0
while read -r page; do
  dir=$(dirname "$page")
  for src in $(grep -oE '(src|href)="[^"#:]+(\.(gif|jpg|png|css)|/)"' "$page" | sed -E 's/^(src|href)="//; s/"$//; s|/$|/index.html|'); do
    if [ ! -f "$dir/$src" ]; then
      echo "見つからない: $page → $src" >&2
      missing=1
    fi
  done
done < <(find "$out" -name '*.html')
exit "$missing"
