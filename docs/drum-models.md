# 対応している電子ドラムの機種

設定 ＞ 入力 ＞ MIDI 機器 ＞（機器）＞ **機種** で選べる機種と、もとにした資料の一覧です。
機種ごとのノート番号の割り当ては、どれもメーカーの公式の資料から作りました。
データは `crates/engine/src/drum_models.rs` にあり、機種ごとの違いはこの表のデータだけです（機種専用のコードは書きません）。

## BETA の印

実機で確かめた機種は今のところ **Roland V51** だけです（YAMAHA FGDP-30 も実機で使っていますが、本体でノート番号を変えてあるので、工場出荷の番号は確かめていません）。
それ以外の機種は、資料のとおりに作っただけなので、画面で機種の名前の横に **BETA** の印を付けています。
持っている人に叩いて確かめてもらい、合っていれば BETA を外します（結果を送る仕組みは準備中です。issue #101）。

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
- FGDP-30・FGDP-50: 工場出荷の Trigger の設定（Normal Tx）は General MIDI の並びです。General MIDI を選んでください。
- DTX700・DTX900・DTX-PRO・DTX-PROX: ノート番号がキットごとの設定で、既定の表がありません。General MIDI を選び、合わないパッドは「パッドとキーの割り当て」で直してください。

## これから対応する機種

順に、メーカーごとにまとめて足します。資料でノート番号を決めきれない機種は、推測では入れず、ここにわけを書きます。

| メーカー | 機種 | 資料 | 予定 |
| --- | --- | --- | --- |
| Alesis | Nitro・Nitro Pro・Nitro Ultimate・Nitro Ultimate XL | User Guide に表あり（ハイハットの半開きは 23 など） | 次に対応 |
| EFNOTE | EFNOTE 3 / 5 / 7・EFNOTE mini | Reference Guide に表あり | 次に対応 |
| ATV | aD5 | Reference Guide を確かめる | 次に確かめる |
| Millenium | MPS-150X・MPS-1000 など | 取扱説明書に表あり（MPS-450・MPS-850 は確かめる） | そのあとに対応 |
| Donner | DED-100・DED-200 | 取扱説明書にノート番号の表が無い | 決めきれない |
