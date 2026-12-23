# 対応している電子ドラムの機種

設定 ＞ 入力 ＞ MIDI 機器 ＞（機器）＞ **機種** で選べる機種と、もとにした資料の一覧です。
機種ごとのノート番号の割り当ては、どれもメーカーの公式の資料から作りました。
データは `crates/engine/src/drum_models.rs` にあり、機種ごとの違いはこの表のデータだけです（機種専用のコードは書きません）。

## BETA の印

実機で確かめた機種は今のところ **Roland V51** だけです（YAMAHA FGDP-30 も実機で使っていますが、本体でノート番号を変えてあるので、工場出荷の番号は確かめていません）。
それ以外の機種は、資料のとおりに作っただけなので、画面で機種の名前の横に **BETA** の印を付けています。
持っている人に叩いて確かめてもらい、合っていれば BETA を外します（issue #101）。

### 叩いて確かめる

設定 ＞ 入力 ＞ MIDI 機器 ＞（機器）＞ **叩いて確かめる** で、画面に出た所を 1 か所ずつ叩きます。
パッドの場所と叩き方（ヘッド・リム・クロススティック・エッジ・ベル、ハイハットは閉じた・開いたなど）ごとに 1 回ずつで、最初に届いたノートを機種の表と比べます。
叩かずに 8 秒たつと次へ進みます（キーボードは Space で飛ばし、Esc でやめます）。叩いても割り当ては変わりません。

終わると「確かめた結果」の一覧に、場所ごとに届いたノート（表と違えば赤で、表の番号と並べて）と、ハイハットのペダルの値の幅が出ます。
「結果を送る」で、この内容を入れた [Google フォーム](https://docs.google.com/forms/d/e/1FAIpQLSd0Bc7AMTZj8KlDstFGCym9V1l1fntR7OozcZV0K-81-tW7Ww/viewform)をブラウザで開きます。中身を見て「送信」を押すと届きます（ログインは要らず、メールアドレスも集めません）。同じ内容はクリップボードにも入ります。
入るのは機種、機器の名前、場所ごとのノートとベロシティ、ペダルの値の幅、アプリのバージョンと OS で、フォルダの場所や PC の名前は入れません。

## 機種の選ばれ方

- はじめてつないだとき、MIDI のポートの名前から機種を選びます（`TD-17` → Roland TD-17）。
  各社ともポートの名前を資料に書いていないので、ここは推測です。どれとも合わなければ General MIDI にします。
- 前のバージョンで「Roland」を選んでいた機器は、ポートの名前から機種が分かればその機種に、分からなければ「V-Drums」（下の表の標準の割り当て）のままにします。
- 自分で変えたノートの割り当ては、機種を変えても残ります。「機種の割り当てに戻す」で消せます。

## Roland

新しい音源（TD-02 以降）の資料には、工場出荷のノート番号の表がありません（Data List は「パッドごとにノート番号を決められる」という説明だけ）。
表があるのは TD-1 の Owner's Manual だけで、V51 の実機も同じ並びだったので、どの音源もこの並び（V-Drums の標準の並び）にしています。
TD-1 に無いタム 4 と AUX は、V51 の実機の並びです。

| ノート | パッド | ノート | パッド |
| --- | --- | --- | --- |
| 36 | キック | 46 / 26 | ハイハット（開・ボウ / エッジ） |
| 38 / 40 / 37 | スネア（ヘッド / リム / クロススティック） | 42 / 22 | ハイハット（閉・ボウ / エッジ） |
| 48 / 50 | タム 1（ヘッド / リム） | 44 | ハイハットのペダル |
| 45 / 47 | タム 2 | 49 / 55 | クラッシュ 1（ボウ / エッジ） |
| 43 / 58 | タム 3 | 57 / 52 | クラッシュ 2（ボウ / エッジ） |
| 41 / 39 | タム 4 | 51 / 59 / 53 | ライド（ボウ / エッジ / ベル） |
| 27 / 28 | AUX（ヘッド / リム） | | |

ハイハットの開き具合はコントロールチェンジ 4、シンバルのチョークはポリフォニック・アフタータッチです（各音源の MIDI Implementation による）。

| 機種 | セット | 資料 | 状態 |
| --- | --- | --- | --- |
| TD-1 | TD-1K・TD-1KV・TD-1DMK | [TD-1 Owner's Manual](https://static.roland.com/assets/media/pdf/TD-1_eng02_W.pdf) | BETA |
| TD-02 | TD-02K・TD-02KV | [TD-02 MIDI Implementation](https://static.roland.com/assets/media/pdf/TD-02_MIDI_Implementation_eng01_W.pdf) | BETA |
| TD-07 | TD-07KV・TD-07DMK | [TD-07 MIDI Implementation](https://static.roland.com/assets/media/pdf/TD-07_MIDI_Implementation_eng01_W.pdf) | BETA |
| TD-17 | TD-17KV・TD-17KVX | [TD-17 MIDI Implementation](https://static.roland.com/assets/media/pdf/TD-17_MIDI_Imple_eng04_W.pdf) | BETA |
| TD-27 | TD-27KV・TD-27KV2 | [TD-27 MIDI Implementation](https://static.roland.com/assets/media/pdf/TD-27_MIDI_Imple_eng04_W.pdf) | BETA |
| TD-50 | TD-50KV・TD-50KVX | [TD-50 MIDI Implementation](https://static.roland.com/assets/media/pdf/TD-50_MIDI_Imple_eng04_W.pdf) | BETA |
| TD-50X | TD-50K2・TD-50KV2 | [TD-50X MIDI Implementation](https://static.roland.com/assets/media/pdf/TD-50X_MIDI_Imple_eng02_W.pdf) | BETA |
| V31 | TD316・VAD316 | [V31 MIDI Implementation](https://static.roland.com/assets/media/pdf/V31_MIDI_Implementation_eng01_W.pdf) | BETA |
| V51 | TD516・VAD516 | [V51 MIDI Implementation](https://static.roland.com/assets/media/pdf/V51_MIDI_Implementation_eng01_W.pdf) | 実機で確認 |
| V71 | TD716・VAD716 | [V71 MIDI Implementation](https://static.roland.com/assets/media/pdf/V71_MIDI_Implementation_eng01_W.pdf) | BETA |
| V-Drums | 一覧に無い Roland の音源（TD-4・TD-9・TD-11・TD-15・TD-25・TD-30 など） | TD-1 Owner's Manual | V51 と同じ並び |

どの資料も TD-1 Owner's Manual の表（Note numbers (default)）と合わせて使っています。
TD-11・TD-15・TD-25・TD-30 などは、まだ機種を分けていません（TD-11・TD-15・TD-30 は製品のページに資料の PDF が見つからない）。これらの音源では「V-Drums」を選んでください。

## YAMAHA

YAMAHA は機種ごとに既定のノート番号が違います（たとえば DTX502 のクラッシュはボウが 59・エッジが 49 で、General MIDI の読み方だと 59 はライドのエッジになる）。
ハイハットの開き具合はコントロールチェンジ 4（Foot Controller）、チョークはポリフォニック・アフタータッチです。

| 機種 | セット | 資料 | 状態 |
| --- | --- | --- | --- |
| DTX402 | DTX402K・DTX432K・DTX452K | [DTX402K DTX432K DTX452K MIDI Reference](https://data.yamaha.com/files/download/other_assets/8/1181128/dtx402k_432k_452k_en_rm_a0.pdf) | BETA |
| DTX502 | DTX522K・DTX532K・DTX542K・DTX562K・DTX582K | [DTX502 Reference Manual](https://data.yamaha.com/files/download/other_assets/9/329779/dtx502_en_rm_a0.pdf) | BETA |

- DTX402: フットスプラッシュ（83）は左のペダル（LP）に、KP65 の [PADsIN] につないだパッド（57）は右のシンバル（CY）にしています。
- DTX502: スネアの響き線を切ったとき（31・34・27）もスネア、ダブルバス（35）は左のバスドラム（LBD）にしています。パッド 10〜12（15・16・56）は用途が決まっていないので割り当てていません。プリセットのキット 50（GM Kit）はライドのエッジなどの番号が違うので、そのキットで遊ぶときは General MIDI を選んでください。

## Alesis

| 機種 | セット | 資料 | 状態 |
| --- | --- | --- | --- |
| Nitro | Nitro Kit・Nitro Mesh Kit | [Nitro Drum Module User Guide](https://www.alesis.com/rscdn/1886/documents/Nitro%20Drum%20Module%20-%20User%20Guide%20-%20v1.2.pdf) | BETA |
| Nitro Pro | Nitro Pro Kit | [Nitro Pro Drum Module User Guide](https://cdn.inmusicbrands.com/alesis/DoC/nitro/nitrop/Nitro%20Pro%20Drum%20Module%20-%20User%20Guide%20-%20v1.2.pdf) | BETA |
| Nitro Ultimate | Nitro Ultimate Kit | [Nitro Ultimate Drum Module User Guide](https://cdn.inmusicbrands.com/alesis/Nitro%20Ultimate%20Drum%20Module%20-%20User%20Guide%20-%20v1.1.pdf) | BETA |
| Nitro Ultimate XL | Nitro Ultimate XL Kit | [Nitro Ultimate XL Drum Module User Guide](https://cdn.inmusicbrands.com/alesis/nitro-ultimate-xl/Nitro_Ultimate_XL_Drum_Module_-_User_Guide_-_v1.0.pdf) | BETA |

- Nitro・Nitro Pro・Nitro Ultimate は同じ表です。ハイハットは開き具合ごとにノートが分かれ、半開き（23）は HH と HHO のどちらの音符も取れるようにしています。21 はペダルのスプラッシュなので左のペダル（LP）にしています。
- Nitro Ultimate XL はシンバルのエッジとライドのベルが分かれ、チョークはキーのアフタータッチです。半開きのノートはありません。
- Nitro Max・Strike・Command・Crimson・Surge・Turbo・DM シリーズなどは、まだ資料を確かめていません。

## EFNOTE

| 機種 | セット | 資料 | 状態 |
| --- | --- | --- | --- |
| EFNOTE 3 / 5 / 7 | EFNOTE 3・EFNOTE 5・EFNOTE 7 | [EFNOTE 3/5/7 Reference Guide](https://ef-note.com/products/drums/common357/EFNOTE_3_5_7_RG_en04.pdf) | BETA |
| EFNOTE mini | EFNOTE mini | [EFNOTE mini Reference Guide](https://ef-note.com/products/drums/EFNOTEmini/downloads/EFNOTE_mini_RG_en01.pdf) | BETA |

V-Drums とほぼ同じ並びで、シンバルのカップ（54・56）があります。ハイハットのペダルは CC 4 を 0（開き）〜127（閉じ）で送り、チョークはポリフォニック・アフタータッチです。
クラッシュ 3（27・28）は、Roland の AUX と同じく割り当てていません。

## Millenium

| 機種 | 資料 | 状態 |
| --- | --- | --- |
| MPS-150X | [MPS-150X User Manual](https://im.static-thomann.de/pics/atg/atgdata/document/manual/407855_c_407855_modul_en_online.pdf) | BETA（General MIDI と同じ番号） |
| MPS-1000 | [MPS-1000 E-Drum Module User Manual](https://images.static-thomann.de/pics/atg/atgdata/document/manual/c_511732_528678_v2_r2_en_online.pdf) | BETA |

- MPS-1000 の EXT の入力（41・39）はタム 4 に、半開き（23）は HH と HHO のどちらでも、ペダルのスプラッシュ（21）は左のペダルにしています。
- MPS-450・MPS-850 は取扱説明書に既定のノート番号の表がありません。General MIDI を選び、合わないパッドは「パッドとキーの割り当て」で直してください。

## Simmons

| 機種 | 資料 | 状態 |
| --- | --- | --- |
| SD500 | [Simmons SD500 Manual](https://simmonsdrums.net/wp-content/uploads/2022/09/Simmons-SD500-Manual.pdf) | BETA（General MIDI と同じ番号） |
| Titan 50 | [Simmons Titan 50 Manual](https://simmonsdrums.net/wp-content/uploads/2022/09/Simmons-Titan-50-Manual.pdf) | BETA |
| Titan 70 | [Simmons Titan 70 Manual](https://simmonsdrums.net/wp-content/uploads/2023/12/Simmons-Titan-70-Manual.pdf) | BETA |
| Titan 90 | [Simmons Titan 90 Owner's Manual](https://simmonsdrums.net/wp-content/uploads/2026/06/Simmons-Titan-90-Owners-Manual.pdf) | BETA |

- 半開き（86・Titan 90 はエッジの 24 も）は HH と HHO のどちらでも、ペダルのスプラッシュ（85）は左のペダルにしています。
- Titan 90 のスネアの 3 つのゾーン（38・87・88）はどれもスネア、ハイハットのベル（60）は閉じた側にしています。
- EXP1・EXP2（77〜80）は用途が決まっていないので割り当てていません。

## GEWA

G3 の Owner's Manual の MIDI の一覧（Drum Kit Trigger List）は、題が「GEWA G3 & G5 & G9」で、G5 の Owner's Manual にも同じ表があります。3 機種とも同じ割り当てにしています。

| 機種 | セット | 資料 | 状態 |
| --- | --- | --- | --- |
| G3 | G3 Studio | [GEWA G3 Owner's Manual](https://digitaldrums.gewamusic.com/manuals/gewadrums/01Digital%20Drums/01Module/g3/G3-OM-English_FINAL.pdf) | BETA |
| G5 | G5 Studio・G5 Pro | 同上、[GEWA G5 Owner's Manual](https://images.static-thomann.de/pics/atg/atgdata/document/manual/531698_g5_om_en_owners_manual.pdf) | BETA |
| G9 | G9 Studio・G9 Pro 5・G9 Pro 6 | 同上（G3 の資料の表） | BETA |

- ハイハットは開き 46・26、閉じ 42・22（資料では「前のハイハットの設定」の番号）です。あいだの 2 段（23・24 と 20・25）とベル（19）は開き具合が書いていないので、HH と HHO のどちらの音符も取れるようにしています。ペダルのスプラッシュ（21）は左のペダルです。
- 22〜25 は、資料の番号順の表では AUX のベルとも書いてあります。ハイハットとして読みます。
- クラッシュのベルは 17・18、AUX 1〜4 は 88〜95（割り当てなし）。チョークはキーのアフタータッチです。

## ゲームパッド

Xbox・PlayStation のコントローラーや、ゲーム機用の USB のドラムコントローラーもつなげます（gilrs で読む。Windows・macOS・Linux）。つないだゲームパッドは 1 つずつ「Gamepad: <名前>」という MIDI の機器として一覧に並び、機種は「そのほか」の「ゲームパッド」になります。アプリがボタンを押したらノートオン（チャンネル 10、ベロシティ 100）、離したらノートオフに置き換えるので、割り当て・「順に叩いて割り当てる」・判定は電子ドラムと同じです。ボタンの名前は W3C の [Standard Gamepad](https://www.w3.org/TR/gamepad/#remapping) の並びです。

| ボタン | ノート | レーン |
| --- | --- | --- |
| 十字キーの上・下・左・右 | 14・15・16・17 | HT・LT・SD・FT（メニューの上・下・左・右） |
| A・× | 1 | SD |
| B・○ | 2 | FT |
| X・□ | 3 | HH |
| Y・△ | 4 | CY（決定） |
| LB・L1 | 5 | LC（戻る） |
| RB・R1 | 6 | RD |
| LT・L2 | 7 | LP |
| RT・R2 | 8 | BD |

- Select・Start・ホーム・スティックの押し込み（9〜13）とそのほかのボタン（32〜95）は割り当てていません。「パッドとキーの割り当て」で好きなレーンにできます。
- 強さは送れないので、アクセントの練習には向きません。実機ではまだ確かめていないので BETA の印が付きます。

## 対応していない機種

資料でノート番号を決めきれない機種は、推測では入れません。どれも General MIDI を選び、合わないパッドは「パッドとキーの割り当て」で直してください。

| メーカー | 機種 | わけ |
| --- | --- | --- |
| YAMAHA | DTX700・DTX900・DTX-PRO・DTX-PROX | ノート番号がキットごとの設定で、既定の表が無い |
| YAMAHA | FGDP-30・FGDP-50 | 工場出荷の Trigger の設定（Normal Tx）が General MIDI の並び（機種を分けなくてよい） |
| ATV | aD5 | 取扱説明書・Reference Guide に既定のノート番号の表が無い |
| Millenium | MPS-450・MPS-850 | 取扱説明書に既定のノート番号の表が無い |
| Donner | DED-100・DED-200 | 取扱説明書に既定のノート番号の表が無い |
| NUX | DM-210・DM-8 など | メーカーの公式の資料が見つからない（取扱説明書の写しが他のサイトにあるだけ） |
| Aroma | TDX-16・TDX-21 など | 同上 |
| Medeli | DD-610・DD-638 など | 同上 |

ほかの機種も、公式の資料が見つかりしだい足します。
