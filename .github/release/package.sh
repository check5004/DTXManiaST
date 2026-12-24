#!/usr/bin/env bash
# build で作った実行ファイルを OS ごとにまとめて dist/ に置き、リリースの説明 notes.md を作る
# （.github/workflows/release.yml の release から呼ぶ。build の成果物は bin/bin-<OS>/ にある）。
# 引数: タグ（v0.1.0 など）
set -euo pipefail
tag=$1
here=.github/release
repo=${GITHUB_REPOSITORY:-check5004/DTXManiaST}
# Velopack の packId（velopack.sh。更新を続けるため前の名前のまま）。.nupkg の名前の頭になる
pack_id=DTXmaniaNXT
download="https://github.com/$repo/releases/download/$tag"

rm -rf dist stage notes.md
mkdir -p dist stage

# このアプリと、使っているライブラリのライセンスの表記。どのまとめにも入れる
command -v cargo-about > /dev/null || cargo install --locked cargo-about --features cli
cargo about generate --locked --fail -m crates/app/Cargo.toml -c "$here/about.toml" \
  -o stage/THIRD-PARTY-LICENSES.html "$here/about.hbs"
cp LICENSE stage/LICENSE.txt

win=bin/bin-Windows/dtxmaniast.exe
velopack=bin/bin-Windows/velopack
version=${tag#v}
mac=bin/bin-macOS/dtxmaniast
linux=bin/bin-Linux/dtxmaniast

if [ ! -f "$win" ]; then
  echo "::error::Windows の exe ができていない。build (windows-latest) のログを見る"
  exit 1
fi
# C のランタイムを exe に入れたか（.cargo/config.toml の crt-static。vcruntime140.dll を読むなら、VC++ の再頒布パッケージが無い PC で起動しない）
if objdump -p "$win" | grep -i 'DLL Name' | tee /dev/stderr | grep -qi 'vcruntime\|msvcp'; then
  echo "::warning::exe が VC++ のランタイムの DLL を読む（crt-static が効いていない）"
fi

# Windows: 落とすのはインストーラー 1 つだけ（どれを落とせばいいか迷わないように、exe 単体や zip は載せない）。
# 名前は版によらず同じにして、releases/latest/download/DTXManiaST-Setup.exe でいつも最新が落とせるようにする。
# ほかに自動更新の材料（この版の .nupkg と releases.win.json。アプリが GitHub から読む）を載せる。
# vpk download で落とした前の版の .nupkg は前のリリースにあるので載せ直さない
# （vpk の名前は DTXmaniaNXT-win-Setup.exe、DTXmaniaNXT-<版>-full.nupkg のような形（頭は packId）。版によって少し違うので広めに探す）
setup=$(find "$velopack" -maxdepth 1 -name '*-Setup.exe' | head -n1)
full=$(find "$velopack" -maxdepth 1 -name "$pack_id-$version-*full.nupkg" | head -n1)
if [ -z "$setup" ] || [ -z "$full" ] || [ ! -f "$velopack/releases.win.json" ]; then
  echo "::error::Windows のインストーラーか自動更新の材料ができていない。build (windows-latest) の velopack.sh のログを見る"
  ls -l "$velopack" || true
  exit 1
fi
cp "$setup" dist/DTXManiaST-Setup.exe
cp "$velopack/releases.win.json" "$full" dist/
find "$velopack" -maxdepth 1 -name "$pack_id-$version-*delta.nupkg" -exec cp {} dist/ \;
# ライセンスの表記は exe と別のファイルで載せる（macOS と Linux はまとめの中にも入れる）
cp stage/THIRD-PARTY-LICENSES.html dist/

# macOS と Linux: 実行の権限を保つため tar.gz（build の成果物は権限が落ちているので付け直す）
pack_unix() {
  local bin=$1 label=$2 dir="DTXManiaST-$tag-$2"
  if [ ! -f "$bin" ]; then
    echo "::warning::$label の実行ファイルができなかったので載せない（あとで Run workflow で足せる）"
    return
  fi
  mkdir "stage/$dir"
  install -m 755 "$bin" "stage/$dir/dtxmaniast"
  cp stage/LICENSE.txt stage/THIRD-PARTY-LICENSES.html "stage/$dir/"
  tar -czf "dist/$dir.tar.gz" -C stage --owner=0 --group=0 "$dir"
}
pack_unix "$mac" macos-arm64
pack_unix "$linux" linux-x64

(cd dist && sha256sum -- * > SHA256SUMS.txt)
ls -l dist/

# リリースの説明。載せられたファイルだけ並べる。その版で変わったことは changes/<version>.md（英語は <version>.en.md）に
# 書いておくと先頭に入る
{
  # 1.0 になるまで（メジャーが 0 の間）は、ベータ版だと一番上に書く（アプリのタイトル画面と設定にも BETA と出る）
  if [[ $version == 0.* ]]; then
    echo "> **BETA**: このバージョンはベータ版です。1.0 になるまでは開発中で、内容はこれからも変わることがあります。"
    echo
  fi
  if [ -f "$here/changes/$version.md" ]; then
    echo "## このバージョンの主な変更"
    echo
    cat "$here/changes/$version.md"
    echo
  fi
  if [ -f "$here/changes/$version.en.md" ]; then
    echo "## What's New"
    echo
    cat "$here/changes/$version.en.md"
    echo
  fi
  echo "## ダウンロード"
  echo
  echo "- **Windows（64 ビット）**: [DTXManiaST-Setup.exe]($download/DTXManiaST-Setup.exe)。Windows はこれ 1 つだけです。ダブルクリックするとインストールして起動します（管理者の権限は要りません）。次からはスタートメニューかデスクトップの DTXManiaST から起動します。新しいバージョンが出ると、タイトル画面のメニューの下に表示され、そこからアップデートできます。"
  if [ -f "dist/DTXManiaST-$tag-macos-arm64.tar.gz" ]; then
    echo "- macOS（Apple シリコン）: [DTXManiaST-$tag-macos-arm64.tar.gz]($download/DTXManiaST-$tag-macos-arm64.tar.gz)"
  fi
  if [ -f "dist/DTXManiaST-$tag-linux-x64.tar.gz" ]; then
    echo "- Linux（x86_64）: [DTXManiaST-$tag-linux-x64.tar.gz]($download/DTXManiaST-$tag-linux-x64.tar.gz)（\`libasound2\` と \`libudev1\` が要ります）"
  fi
  echo
  echo "下の一覧のほかのファイルは、ダウンロードしなくてかまいません（\`.nupkg\` と \`releases.win.json\` はアプリがアップデートに使うファイル、\`THIRD-PARTY-LICENSES.html\` は使っているライブラリのライセンスの表記、\`SHA256SUMS.txt\` はダウンロードしたファイルの確認用、Source code は GitHub が自動で付けるソースです）。"
  echo
  cat "$here/notes.md"
} > notes.md
cat notes.md
