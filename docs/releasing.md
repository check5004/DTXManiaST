# リリースの出し方

機能や直しの PR では `version` を上げません。いくつかの変更が `main` に入ってから、バージョンを上げる PR を 1 つ出して、まとめて 1 回でリリースします（同時にいくつも作業が進んでいるとき、リリースのワークフローで Actions が詰まらないように）。

1. `Cargo.toml` の `[workspace.package]` の `version` を上げる PR を出して `main` に入れる（[SemVer](https://semver.org/lang/ja/)。1.0 までは、遊び方や記録が変わるときに 0.x の x を、直しだけなら最後の数を上げる）。
2. `main` に入ると [Release](../.github/workflows/release.yml) のワークフローが、タグ `v<version>`（例: `v0.2.0`）と GitHub のリリースを作り、Windows のインストーラー `DTXManiaST-Setup.exe`（ユーザーがダウンロードするのはこれ 1 つだけ）と自動更新の材料（そのバージョンの `.nupkg` と `releases.win.json`）、macOS と Linux の tar.gz、`THIRD-PARTY-LICENSES.html`、`SHA256SUMS.txt` を載せます。リリースの説明は、そのバージョンで変わったこと（下の「変更点の書き方」）、ダウンロードの案内と `.github/release/notes.md`、前のリリースから入った PR の一覧の順に並びます。
3. macOS か Linux のビルドだけ落ちたときは、Windows の分だけでリリースします。あとで Actions の画面から Release を Run workflow で動かすと、そのタグのコミットから作り直してファイルと説明のダウンロードの一覧を差し替えます。
   - GitHub の実行機（とくに macOS）が足りないと、ジョブは実行機が付かないまま 15 分で取り消されます。そうなったジョブは [Retry without runner](../.github/workflows/retry-runner.yml) が 2 回までやり直し、通ればそのファイルがリリースに足されます（CI も同じ）。

## 変更点の書き方

バージョンを上げる PR で、そのバージョンで変わったことを 2 つの言語で書きます。両方が無いと `cargo test` が落ちます（`crates/app/src/whats_new.rs`）。

- `.github/release/changes/<version>.md`（日本語）
- `.github/release/changes/<version>.en.md`（英語。直訳にせず、短く）

書いた文は、リリースの説明のほか、アプリの中の 3 か所に出ます。アップデートする前（タイトルの「アップデート」の行か、設定 ＞ 全般の「アップデートを確認」を選んだとき）、アップデートして起動し直したあとのタイトル、設定 ＞ 全般の「変更点」です。アプリは画面の言語の文だけを出します。

形は、2 段までの箇条書きです。1 段目の頭の太字が、アプリでは題になります。使えるのは太字、`` ` `` で囲んだコード、リンクだけです（アプリでは、太字とコードの印は消え、リンクは文だけになります）。

```markdown
- **変わったことを 1 文で。** そのあとに説明を続けます。
  - 細かいことは 1 段下げて書きます。
```

## ビルドのしかけ

ビルドと詰め方は `.github/release/` のスクリプトにあります。Windows の exe は C のランタイムを入れて作るので（`.cargo/config.toml` の `crt-static`）、VC++ の再頒布パッケージが無い PC でも起動します。ライセンスの表記（`THIRD-PARTY-LICENSES.html`）は [cargo-about](https://github.com/EmbarkStudios/cargo-about) で作り（ひな形は `.github/release/about.hbs`、スキン・声・アイコンの扱いもここに書く）、リリースに載せるほか、Windows のインストール先と macOS・Linux の tar.gz にも `LICENSE.txt` と一緒に入れます。

Windows のインストーラーと自動更新は [Velopack](https://velopack.io) で作ります（`.github/release/velopack.sh`。アプリの側は `crates/app/src/update.rs`）。前のリリースの材料をダウンロードして、前のバージョンとの差分の `.nupkg` も作るので、アップデートでダウンロードするのは変わったところだけです。インストールしたアプリは、GitHub の新しい 10 個のリリースにある `releases.win.json` を読んで新しいバージョンを探します。
