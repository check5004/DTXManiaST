## はじめに

- DTXManiaST は、DTXMania のファンが個人で作っている非公式のソフトです。DTXMania・DTXManiaNX の開発者の方々とは関係ありません（[クレジットと権利](https://github.com/check5004/DTXManiaST/blob/main/README.ja.md#クレジットと権利)）。
- 画面の画像と効果音はアプリに入っているので、ほかに何も用意しなくても遊べます。画像も効果音も声もすべて DTXManiaST のために作ったもので、画面の配置は DTXManiaNX v2.0 にならっています（出どころと扱いは [assets/README.md](https://github.com/check5004/DTXManiaST/blob/main/assets/README.md)）。声は VOICEVOX:春日部つむぎ です。
- 初めて起動すると案内の画面が開き、言語・電子ドラム・曲・遅れの合わせ方を 1 つずつ決められます。曲のフォルダは、あとからでもタイトル画面の CONFIG（設定）→「曲」の「フォルダを追加」で選べます（ウィンドウにドロップしても追加できます）。曲をまだ持っていなくても、最初から入っているデモ曲「Neon Skyline」で遊べます。
- 新しいバージョンがあると、タイトル画面のメニューの下に「新しいバージョン」の行が出ます。選ぶと変更点を表示し、そこからダウンロードしてアップデートできます（設定の「全般」の「アップデート」で、お知らせ・自動・確認しない を選べます）。
- 設定と遊んだ記録は `%APPDATA%\DTXManiaST` に残ります。アップデートしても、インストールし直しても引き継がれます。exe 単体で使っていた人は、Setup.exe で一度インストールし直してください（古い exe は消してかまいません）。
- 署名をしていないので、Windows で「Windows によって PC が保護されました」と出たら「詳細情報」→「実行」を押してください。macOS では展開したフォルダで `xattr -d com.apple.quarantine dtxmaniast` を実行してから起動します。macOS 版と Linux 版は自動テストで確かめているだけで、実機ではまだ動かしていません。
- 使い方は [README](https://github.com/check5004/DTXManiaST/blob/main/README.ja.md) と[詳しい使い方](https://github.com/check5004/DTXManiaST/blob/main/docs/guide.ja.md)にあります（[English README](https://github.com/check5004/DTXManiaST#readme)）。
