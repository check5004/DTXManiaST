# テスト譜面セット

DTX の読み方を確かめるための、小さいオリジナルの譜面です。`<名前>.dtx` と、読んだ結果の正解 `<名前>.expected.json` の組になっています。
正解は手で計算した値です（パーサーの出力をそのまま写したものではありません）。

DTX Web Editor と同じ譜面・同じ正解を共有し、両方のテストで回すことを目指しています。

## 正解の形式

```json
{
  "title": "曲名",
  "level": 3.0,
  "notes": [{ "ms": 2000, "lane": "BD", "measure": 1, "pos": "1/4" }]
}
```

- `notes` は叩く音符（チャンネル 0x11〜0x1C）を時刻順、同じ時刻はレーン順（HH, SD, BD, HT, LT, CY, FT, HHO, RD, LC, LP, LBD）に並べたもの
- `ms` は曲頭からのミリ秒。比べるときは 0.01ms までの差を許す
- `level` は省略できる
- `auto`（省略できる）は自動で鳴らす音（BGM、効果音 0x61〜0x92、ギターとベースのチップ）を時刻順、同じ時刻は譜面の並び順に並べたもの。`kind` は `BGM`、`SE65`（効果音のチャンネル）、`DRUM84`、`GUITAR`、`BASS`。`cut_ms` は次の音で止める時刻（SE01〜SE05、ギター、ベースは同じ組の次の音で前の音を止める）
- `volume` と `pan`（省略できる）は `#WAVzz` の番号ごとの音量（0〜100）と左右（-100〜100）
- `empty_hits` と `hidden`（省略できる）は空打ちの音（0xB1〜）と見えない音符（0x31〜）を時刻順に
- `rim_wavs`（省略できる）はスネアの音符の音のうち、リムの音らしいもの（音のファイル名か `#WAVzz` の行の注釈に rim・stick・リムなどが入っているもの）の `#WAVzz` の番号を小さい順に
- `sound_kinds`（省略できる）はドラムのレーンに無い音（スプラッシュ・チャイナ・クラップなど）の音符の、`#WAVzz` の番号とレーンの組ごとの種類（`splash`・`china`・`cowbell`・`clap`・`tambourine`・`shaker`・`percussion`）。名前で分からない音は入れない
- `rim_names`（省略できる）はリムの音の名前から分かる種類を `#WAVzz` の番号ごとに。`CrossStick`（stick・cross・rim click・GM の 37 番、カタカナのスティック・クロス）、`Rimshot`（rimshot・open rim・リムショット）、`Rim`（どちらとも分からない）。ファイル名と注釈の両方に手がかりがあれば、クロススティック、リムショット、リムの順に強い方
- `extra_lanes`（省略できる）は譜面が決めた特殊な音の追加レーン（`#EXLANE1`・`#EXLANE2`）の、1 本目と 2 本目の種類を `SoundKind::ALL` の並び（splash・china・cowbell・clap・tambourine・shaker・percussion）で
- `chokes`（省略できる）はシンバルのチョーク（シンバルのレーンのチャンネル＋0x30、DTXManiaST と DTX Web Editor だけの書き方）を時刻順、同じ時刻はレーン順に。`lane` は止めるシンバルのレーン（LC・CY・RD）。`measure` と `pos` は音符と同じ
- `ride_bells`（省略できる）は譜面に書いたライドのベルの印（`#RIDEBELL`）の `#WAVzz` の番号を小さい順に
- `ride_bell_named`（省略できる）はライドのレーンの音のうち、名前（ファイル名か、ひな形の見出しでない注釈）に bell・cup・ベル・カップが入っているもの（カウベルなどは入れない）の `#WAVzz` の番号を小さい順に
- `measure` は小節の番号（DTX の `#xxxyy` の `xxx`）、`pos` は小節の中の位置を約分した分数（頭は `"0"`）。どちらも省略できる。練習の記録で音符を見分けるのに使う

| 譜面 | 確かめること | 文字コード |
| --- | --- | --- |
| basic | ヘッダ、8 ビート、レベル | Shift_JIS |
| bpm_change | `#BPMzz`（ch08）と 16 進（ch03）の BPM 変化 | Shift_JIS |
| bar_length | 小節長（ch02）が次の変更まで続くこと | Shift_JIS |
| all_lanes | 12 レーンのチャンネル対応 | UTF-8 |
| auto_sounds | 自動で鳴る音、次の音で止める組、`#VOLUME` / `#PAN`、空打ちの音と見えない音符 | UTF-8 |
| snare_rim | スネアのリムの音符の見分け（ファイル名と注釈、`lim` は数えない、ほかのレーンの音は見ない） | UTF-8 |
| special_sounds | ドラムのレーンに無い音の見分け（ファイル名と注釈、左ペダルのスプラッシュ・スネアに重ねたクラップ・レーンの名前で始まる注釈は入れない） | UTF-8 |
| snare_rim_kinds | リムショットとクロススティックの名前での見分け（`037_Rimshot ;CROSS STICK` はクロス、`370` は 37 番でない） | UTF-8 |
| template_headings | ひな形の見出しのままの注釈（`SE1 Hand Clap`・`SE1 Side Stick`・`CY* China` など）は特殊な音とリムの見分けに使わない。ファイル名で分かる音と見出しでない注釈は見る | UTF-8 |
| extra_lanes | 特殊な音の追加レーン（`#EXLANE1`・`#EXLANE2`）。区切りは空白かカンマ、大文字・小文字は問わない、知らない名前は飛ばす、両方に書いた種類は 1 本目 | UTF-8 |
| chokes | シンバルのチョーク（0x4A・0x46・0x49）。ハイハット・スネア＋0x30 はチョークでない、同じ所の 2 つは 1 つ、音符には数えない | UTF-8 |
| ride_bell | ライドのベルの印（`#RIDEBELL`）。区切りは空白かカンマ、大文字・小文字は問わない、2 文字でない語と `none` は飛ばす。名前の手がかり（カウベルとひな形の見出しは入れない） | UTF-8 |
