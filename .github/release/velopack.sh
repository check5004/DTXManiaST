#!/usr/bin/env bash
# Windows のインストーラー（Setup.exe）と自動更新の材料を Velopack の vpk で作り、out/velopack/ に置く
# （build.sh から Windows のときに呼ぶ。cargo build を済ませてから）。アプリ側は crates/app/src/update.rs。
#
# - 前のリリースの更新の材料を落としてきて、前の版との差分（delta）も作る。落とせなければ全体だけ
# - Setup.exe は管理者の権限なしで %LocalAppData%\DTXmaniaNXT に入れ、スタートメニューとデスクトップに置く
#   （フォルダの名前は packId。アプリの名前を DTXManiaST に変えても、入っているアプリの更新が続くように packId は
#   前の名前の DTXmaniaNXT のまま変えない。名前が変わるのは exe（mainExe）とショートカット（packTitle）だけで、
#   前の版から更新すると Velopack がショートカットの行き先と名前を直す）
# - Setup.exe と Update.exe（アプリと機能の一覧）のアイコンは --icon。ショートカットは exe に埋め込んだアイコン（crates/app/build.rs）
# - インストール先には exe と、ライセンスの表記（LICENSE.txt・THIRD-PARTY-LICENSES.html）を入れる
# - この版の変更点（changes/<version>.md と <version>.en.md）を releases.win.json と .nupkg に入れる。
#   前の版のアプリが、アップデートする前に画面の言語の分を見せる（crates/app/src/whats_new.rs）
# - リリースに載せるのは package.sh（Setup.exe、この版の .nupkg、releases.win.json）
set -euo pipefail

version=$(sed -n '/^\[workspace\.package\]/,/^\[/{s/^version *= *"\([^"]*\)".*/\1/p}' Cargo.toml)
repo="https://github.com/${GITHUB_REPOSITORY:-check5004/DTXManiaST}"
# vpk はアプリの velopack クレートと同じ版にそろえる（Cargo.lock）
vpk_version=$(sed -n '/^name = "velopack"$/{n;s/^version = "\(.*\)"$/\1/p}' Cargo.lock)
if [ -z "$vpk_version" ]; then
  echo "::error::Cargo.lock に velopack が無い"
  exit 1
fi

dotnet --list-sdks
dotnet tool install -g vpk --version "$vpk_version"
export PATH="$PATH:$HOME/.dotnet/tools"

pack=stage/velopack
out=out/velopack
rm -rf "$pack" "$out"
mkdir -p "$pack" "$out"
cp target/release/dtxmaniast.exe "$pack/DTXManiaST.exe"
# ライセンスの表記もインストール先に置く（MIT などは、配る実行ファイルに表記を添える決まり）。
# 中身は package.sh がリリースに載せるものと同じ（about.toml・about.hbs）
command -v cargo-about > /dev/null || cargo install --locked cargo-about --features cli
cargo about generate --locked --fail -m crates/app/Cargo.toml -c .github/release/about.toml \
  -o "$pack/THIRD-PARTY-LICENSES.html" .github/release/about.hbs
cp LICENSE "$pack/LICENSE.txt"

# 前の版の材料（差分を作るのに使う）
if ! vpk download github --repoUrl "$repo" -o "$out"; then
  echo "::warning::前のリリースの更新の材料を落とせなかったので、差分なしで作る"
  rm -rf "$out"
  mkdir -p "$out"
fi
# 同じ版を作り直すとき（Run workflow）は、落としてきたこの版を使わない
if grep -Eq "\"Version\": *\"$version\"" "$out/releases.win.json" 2> /dev/null; then
  echo "$version はもうリリースにあるので、差分なしで作り直す"
  rm -rf "$out"
  mkdir -p "$out"
fi

# 変更点。2 つの言語をまとめ、始まりの行（# English と # 日本語）で分ける（whats_new.rs の EN・JA と同じ）
changes=.github/release/changes
notes=()
if [ -f "$changes/$version.en.md" ] && [ -f "$changes/$version.md" ]; then
  {
    printf '# English\n\n'
    cat "$changes/$version.en.md"
    printf '\n# 日本語\n\n'
    cat "$changes/$version.md"
  } > stage/changes.md
  notes=(--releaseNotes stage/changes.md)
else
  echo "::warning::$version の変更点（$changes/$version.md と $version.en.md）が無いので、アプリでは変更点を出さない"
fi

vpk pack \
  --packId DTXmaniaNXT \
  --packVersion "$version" \
  --packDir "$pack" \
  --mainExe DTXManiaST.exe \
  --packTitle DTXManiaST \
  --packAuthors check5004 \
  --icon assets/icon/dtxmaniast.ico \
  "${notes[@]}" \
  --noPortable \
  --outputDir "$out"
ls -l "$out"
