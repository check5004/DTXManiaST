<p align="center">
  <img src="docs/readme/hero.ja.svg" width="960" alt="DTXManiaST。DTX 譜面で遊んで、苦手なフレーズを集中練習。ファンが作っている非公式の練習ソフトで、ドラム専用。電子ドラム向けで、Windows 版のほか macOS・Linux 版もあります。">
</p>

<p align="center">
  <a href="https://github.com/check5004/DTXManiaST/releases/latest/download/DTXManiaST-Setup.exe"><img src="docs/readme/download.ja.svg" width="384" alt="Windows 版をダウンロード（無料）"></a>
</p>

<p align="center">
  <a href="README.md">English</a> · <b>日本語</b>
</p>

<p align="center">
  DTX 譜面で遊べる、ドラム専用の無料のゲーム兼練習ソフトです。<br>
  対応 OS は Windows（64bit）。macOS 版・Linux 版も<a href="https://github.com/check5004/DTXManiaST/releases/latest">リリースページ</a>にありますが、自動テストで確かめているだけで、実機ではまだ動かしていません。<br>
  <b>ベータ版</b>です。1.0 になるまでは開発中で、内容はこれからも変わることがあります。不具合やご意見は <a href="https://github.com/check5004/DTXManiaST/issues">Issue</a> でお寄せください。<br>
  <sub>英語と日本語に対応。以前の名前は DTXmaniaNXT です。</sub>
</p>

<p align="center">
  <img src="docs/readme/shots/play.ja.gif" width="800" alt="演奏画面。10 色のレーンをチップが判定ラインへ流れてきて、叩くたびに PERFECT や GREAT が表示され、コンボが伸び、左のスコアとゲージが増えていく">
  <br>
  <sub>「Neon Skyline」の MASTER をプレイ中。画像に出てくる曲は、この README 用に用意したデモ曲です（<a href="#画像について">画像について</a>）。</sub>
</p>

## このソフトについて

DTXManiaST は、DTXMania のファンが個人で作っている非公式のソフトです。ドラムだけに絞り、何度もミスする小節を見つけて練習することに力を入れています。

DTX 形式を生んだ FROM さんの DTXMania、limyz さんと fisyher さんの DTXManiaNX、画面の配置のお手本にさせてもらった BocuD さんの DTXManiaNX v2.0 と、20 年以上にわたる DTXMania のコミュニティの積み重ねがあって、このソフトがあります。これらの開発者とは関係のない非公式のもので、取って代わるつもりもありません。ギターやベース、スキンの差し替え、ASIO での音の出力など、DTXManiaNX にあってこのソフトに無いものはたくさんあります。そうした遊び方をしたいときは、DTXManiaNX を使ってください。詳しくは[クレジットと権利](#クレジットと権利)をご覧ください。

## 特長

<table>
<tr>
<td width="33%" valign="top">
<b>🥁 手持ちの DTX 曲がそのまま遊べる</b><br>
曲フォルダを指定するか、ウィンドウにドラッグ＆ドロップするだけ。ダウンロードした zip もドロップすれば追加され、その曲が選ばれます。<code>set.def</code>・<code>box.def</code>、WAV・OGG・MP3 に加え、古い曲で使われている XA 形式の音にも対応しています。
</td>
<td width="33%" valign="top">
<b>🎛️ 電子ドラムにしっかり対応</b><br>
USB-MIDI でつなげばすぐに叩けます。ハイハットの開き具合やチョーク、リムショットとクロススティック、ベロシティまで読み取ります。譜面に入っているスプラッシュ・チャイナ・クラップなどの音にも対応しています。キーボードでも遊べます。
</td>
<td width="33%" valign="top">
<b>🎯 叩いた時刻で判定</b><br>
叩いた瞬間の時刻を記録し、曲の再生位置と比べて判定します。
</td>
</tr>
<tr>
<td valign="top">
<b>🔁 練習モード</b><br>
数小節をループしながら、70 → 80 → 90 → 100 % とテンポを上げていきます。何度もミスしている拍もひと目で分かります。
</td>
<td valign="top">
<b>📈 苦手が見える</b><br>
叩いたチップは 1 つずつ記録しています。リザルト画面で、苦手な小節やフレーズ、叩き方のクセを確認できます。
</td>
<td valign="top">
<b>🖼️ なじみのある画面</b><br>
画面の配置は BocuD さんの DTXManiaNX v2.0 にならい、絵と音はこのソフトのために作りました。どちらもアプリに入っているので、ほかに用意するものはありません。
</td>
</tr>
<tr>
<td valign="top">
<b>🥢 曲なしで基礎練習</b><br>
クリックに合わせて叩く短い練習が 118 種類。タイミング、ルーディメンツ、アクセント、ビート、フィル、足などがそろっていて、それぞれに「やさしい」「ふつう」「むずかしい」の難しさが付いています。たいていは 1 分かからずに終わります。「今日のメニュー」なら 5・10・15 分の組み合わせをおまかせで作ります。
</td>
<td valign="top">
<b>🧭 曲の練習のやり方は 10 種類</b><br>
テンポを段階的に上げるほかに、パート練習、お手本と交互、積み上げ、曲のブレイク、音符を隠す、苦手めぐり、フィルだけ、つなぎ目、正しいパッドを叩くまで曲が待つ「待ちモード」があります。
</td>
<td valign="top">
<b>🎬 リプレイと上達の記録</b><br>
過去のプレイは、リザルト画面や選曲画面のスコアランキングから見直せます。曲ごとの練習時間や伸びも、すぐに確認できます。
</td>
</tr>
</table>

## はじめかた

<p align="center"><img src="docs/readme/steps.ja.svg" width="960" alt="1. インストール：Setup.exe を実行するだけで、管理者権限は不要。2. 曲を追加：DTX の曲フォルダを選ぶか、ウィンドウにドロップ。3. つないで遊ぶ：電子ドラムを USB-MIDI でつなげば自動で認識"></p>

1. **インストール**　[DTXManiaST-Setup.exe](https://github.com/check5004/DTXManiaST/releases/latest/download/DTXManiaST-Setup.exe) をダウンロードして実行すると、インストールが終わってそのまま起動します。ユーザーごとのインストールなので、管理者権限は要りません。
   まだコード署名をしていないため、「Windows によって PC が保護されました」と表示されることがあります。その場合は「詳細情報」→「実行」と進んでください。
   初めて起動したときは英語の画面です。**Config** →「General」→「Language」で「日本語」を選ぶと、日本語の表示に切り替わります。
2. **曲を追加**　タイトル画面の **Config** から曲フォルダを追加するか、フォルダをウィンドウにドラッグ＆ドロップします。DTX 譜面が入ったフォルダならどこでも使えます。DTXManiaNX でも遊んでいるなら、その `Songs` フォルダを追加すれば、両方で同じ曲を遊べます。あとから増やす曲は、ダウンロードした zip や曲のフォルダをウィンドウにドロップすれば曲フォルダにコピーされます。
3. **電子ドラムをつないで遊ぶ**　起動前に電子ドラムを USB-MIDI でつないでおけば、自動で認識します。電子ドラムがなくても、キーボードで遊べます。

<details>
<summary><b>操作方法</b></summary>

| 操作 | キーボード | 電子ドラム |
| --- | --- | --- |
| カーソル移動 | <kbd>↑</kbd> <kbd>↓</kbd> | HT / LT |
| 決定 | <kbd>Enter</kbd> | CY |
| 戻る | <kbd>Esc</kbd> | LC |
| 難易度の切り替え（選曲画面） | <kbd>Tab</kbd> | HH を 2 回 |
| 並べ替え（選曲画面） | <kbd>←</kbd> <kbd>→</kbd> | SD / FT |
| 簡易設定（選曲画面） | <kbd>F2</kbd> | RD |
| 一時停止（演奏中） | <kbd>Esc</kbd> / <kbd>Space</kbd> | |
| 演奏をやめる（演奏中） | <kbd>Esc</kbd> を 2 回 | |
| 間違えて始めた曲から戻る | <kbd>Esc</kbd> を 2 回 | 最初の音符までに LC を 2 回 |

曲の合間に何気なく叩いても、勝手に何かが始まらないようにしています。

- バスドラムと左ペダル（BD・LP）はメニュー操作に使いません。
- 画面が変わった直後は、少しのあいだパッドが効きません。叩き続けているあいだは、叩くのを止めるまで待ちます。
- 元に戻すのが面倒な操作は、同じパッドを続けて 2 回叩くと確認が出て、CY で「はい」、LC で「いいえ」です。リザルト画面の SD（もう一度）・RD（区間練習）・HH（リプレイ）・FT（補正）、基礎練習の HH・RD、リプレイの RD がこの形です。キーボードの近道はすぐに効きます。
- <kbd>Esc</kbd> を連打しても 1 画面ずつしか戻らず、アプリは終了しません。

キーボードで叩く場合は、<kbd>A</kbd> <kbd>S</kbd> <kbd>Z</kbd> <kbd>D</kbd> <kbd>G</kbd> <kbd>F</kbd> <kbd>H</kbd> <kbd>J</kbd> <kbd>K</kbd> <kbd>L</kbd> が順に LC・HH・LP・SD・HT・BD・LT・FT・CY・RD、<kbd>Q</kbd> がハイハットオープンです。演奏中は <kbd>↑</kbd> <kbd>↓</kbd> で譜面スピード、<kbd>R</kbd> でリトライ、<kbd>←</kbd> <kbd>→</kbd> で巻き戻し・早送りができます。<kbd>F11</kbd> または <kbd>Alt</kbd>+<kbd>Enter</kbd> で全画面の切り替え、<kbd>F9</kbd> でフレームレートと遅延の表示、<kbd>F12</kbd> でスクリーンショットを保存します。
</details>

## 遊ぶ

<p align="center">
  <img src="docs/readme/shots/select.ja.gif" width="720" alt="選曲画面。曲の一覧がなめらかにスクロールし、曲ごとにクリアした難易度の色のランプが付く。ジャケットの下のパネルに、難易度ごとのランクと達成率">
</p>

選曲画面は DTXManiaNX v2.0 の配置にならっています。フォルダや BOX をたどり、曲名・アーティスト・レベル・スキルなどで並べ替えられます。難易度ごとのクリアランプ、ランク、最高達成率も表示します。
DTXManiaNX で遊んだことのある曲なら、`score.ini` に残っている自己ベストを最初に一度だけ読み込むので、ランプやランクは最初から表示されます。
選曲画面の左上には、その譜面のスコア上位 5 件が出ます。▶ が付いたプレイはリプレイで見直せます（クリックするか、<kbd>V</kbd> を押して矢印キーで選びます）。リザルト画面では HH を 2 回叩いて CY（キーボードは <kbd>V</kbd>）で、終わったばかりのプレイを見られます。叩いた所は線で流れてきて、判定ラインに着いた瞬間が叩いた時刻です。線の色は演奏中のずれの数字と同じで、早いと青、遅いと赤です。リプレイを一時停止すると、その小節の譜面とずれが表示され、そこから区間練習も始められます。
簡易設定（<kbd>F2</kbd> か RD）には、メトロノームと **「この曲の記録」** もあります。直近 4 週間の練習時間と、曲ごとのベストや最初からの伸びを確認できます。

<table>
<tr>
<td width="50%" valign="top">
<img src="docs/readme/shots/result.ja.jpg" alt="リザルト画面。ランク S と STAGE CLEARED、判定ごとの数、達成率とスキル。右上にタイミングのずれの分布とおすすめの補正値、その下に苦手な小節">
<br><sub>リザルト画面。ずれの分布と、おすすめの補正値も表示します。</sub>
</td>
<td width="50%" valign="top">
<img src="docs/readme/shots/result-analysis.ja.jpg" alt="リザルトの 2 ページ目。全小節をミスの多さで緑から赤に塗り分けた帯と、苦手なフレーズの一覧。それぞれに練習ボタン">
<br><sub>2 ページ目。苦手な小節やフレーズから、そのまま練習を始められます。</sub>
</td>
</tr>
</table>

## 苦手なところを練習する

<p align="center"><img src="docs/readme/practice.ja.svg" width="960" alt="段をのぼってクリア。70・80・90・100 % の各段を 4 周ずつ。区間のマップには、1 回ミスした拍が黄色、2 回ミスした拍が赤で表示される。同じ拍で 2 回ミスするとその段をやり直し、やり直しが 2 回続くと 1 段下がる"></p>

選曲画面かリザルト画面で <kbd>P</kbd> キーを押すと、練習メニューが開きます（電子ドラムなら、リザルト画面は RD を 2 回叩いて CY、選曲画面は RD で開く簡易設定の一番上）。これまでのプレイから出した苦手な所が並び、それぞれに区間の譜面の絵が付きます。よくミスする音には印が付くので、小節の番号だけでなく、どのフレーズのことかが見て分かります。選んでいる所の音も、練習と同じく 1 小節前のカウントからくり返し流れます。苦手な所を選ぶか、自分で小節を選んで始めます。区間はカウントとメトロノーム付きでループし、遅めのテンポから目標のテンポまで少しずつ上げていきます。練習を終えると練習メニューに戻り、次の苦手な所にカーソルが移ります。

- **1 段は 4 周。** 同じ拍で 2 回ミスしなければ、止まらずに次のテンポへ進みます。
- **同じ拍で 2 回ミスすると**、その段をやり直します。やり直しが 2 回続くと、テンポを 10 % 下げます。
- **いちばん上の段をクリアすると**、その区間は「クリア」として記録されます。あとで曲を通して叩いたとき、その区間がもう苦手でなくなっていれば、リザルト画面に「克服！」と表示されます。
- テンポを落としても、曲の音程は変わりません。判定幅は実際のミリ秒のままなので、ゆっくり叩いても判定が甘くなることはありません。
- **ほかのやり方**　練習メニューの「やり方」の行で切り替えます。自分のパートだけ叩く、お手本と交互に叩く、区間を小節ごとに積み上げる、2 小節ずつ曲の音が消える、音符を隠す（隠している所は暗い帯と ？ で示し、2 小節続けてミスすると音符が戻ります）、苦手な所やフィルをめぐる、正しいパッドを叩くまで曲が待つ「待ちモード」などがあります。

<table>
<tr>
<td width="50%" valign="top">
<img src="docs/readme/shots/practice-menu.ja.jpg" alt="練習メニュー。全小節の帯、苦手な所の一覧（それぞれに小さな譜面の絵）、選んだ所の大きな譜面の絵。よくミスする音には、ミスした回数の印が付く。下に 70・80・90・100% の段">
<br><sub>練習メニュー。苦手な所が譜面の絵で分かります。</sub>
</td>
<td width="50%" valign="top">
<img src="docs/readme/shots/practice-step.ja.gif" alt="練習中。ノーミスで周が終わり「OK! 次は 80%」と表示され、右の段の図が 1 段上がる">
<br><sub>ノーミスで 1 段クリア。次のテンポへ進みます。</sub>
</td>
</tr>
<tr>
<td valign="top">
<img src="docs/readme/shots/practice-clear.ja.gif" alt="練習中。100% の最後の周が終わり、レーンの上に「クリア！」と表示される">
<br><sub>最後の段をクリア。</sub>
</td>
<td valign="top">
<img src="docs/readme/shots/practice-result.ja.jpg" alt="練習の結果。70% から 100% までの段がすべてクリア。練習時間、叩いた周回数、ノーミスの周回数と、ミスした音に印を付ける区間の譜面の絵">
<br><sub>練習の結果。どこでミスしたかも分かります。このあと練習メニューに戻ります。</sub>
</td>
</tr>
</table>

タイトル画面の **Drills（基礎練習）** は、曲を使わない短い練習です。シングルストロークやパラディドルから、シャッフル、変拍子、クリックが途中で消えて体内時計を試すものまで、10 の分類に 118 種類あります。分類の中は「やさしい」（★☆☆）から「むずかしい」（★★★）の順に並び、それぞれ何のための練習かが 1 行で出ます。1 回ごとにカウントから始まり、少しずつテンポが上がって自動で終わり、右手・左手それぞれのずれが分かります。ベロシティを送る電子ドラムなら、アクセントの練習で、アクセントがふだんの音よりはっきり強く出ているかも表示します（比べるのは自分のふだんの強さで、これで不合格にはなりません）。記録には、ミスなしで叩けた一番速いテンポが残ります。やり方（テンポを上げる・限界チャレンジ・持久・見ないで・聞いてまねる）を選ぶか、「今日のメニュー」で 5・10・15 分の組み合わせをおまかせにできます。始めたばかりのうちは「やさしい」練習から出し、ミスなしで叩けるようになると難しいものも混ぜていきます。

<p align="center"><img src="docs/readme/shots/drills.ja.jpg" width="800" alt="基礎練習の画面。左に 10 の分類、真ん中にルーディメンツの練習の一覧（それぞれに ★ が 1〜3 個）、右にパラディドルの譜面（左右の手の R・L とアクセントの印）、やり方と手順の選択、70〜100 BPM のテンポの段、始めるボタン"><br><sub>基礎練習。分類を選んでから練習を選びます。★ の数が難しさです。</sub></p>

## 判定のしくみ

<p align="center"><img src="docs/readme/timing.ja.svg" width="960" alt="叩いた瞬間の時刻で判定。MIDI 入力を受け取った時刻と、曲の再生位置を比べて判定する"></p>

電子ドラムからの入力は、受け取った瞬間に時刻を記録し、曲が実際にどこまで再生されているかと比べて判定します。そのため、ウィンドウサイズやフレームレートによって判定が変わることはありません。

<p align="center"><img src="docs/readme/hit-error.ja.svg" width="960" alt="ずれのバー。左が早く、右が遅い。判定幅を色の帯で示し、叩くたびに線が出て、直近 20 打の平均に印が付く"></p>

- **ずれのバー**　演奏中、スコアの下にある小さなバーに、叩くたびに早い・遅いが表示されます。レーンには重なりません。
- **補正**　機材の遅延に合わせる全体の補正と、音源と譜面が少しずれている曲のための曲ごとの補正があります。
- **おすすめの補正値**　リザルト画面で、最近のプレイから補正値を提案します。FT を 2 回叩いて CY で確かめる（キーボードは <kbd>O</kbd>）と、その値に切り替わります。

## 電子ドラムまわり

<p align="center"><img src="docs/readme/devices.ja.svg" width="960" alt="MIDI 機器ごとに別々の設定。Roland プリセット・チャンネル 10 の電子ドラム音源、ノート番号をカスタムしたパッドコントローラー、キーボードが、どれも同じ 10 レーンにつながる"></p>

- MIDI 機器ごとに、使う・使わない、機種、チャンネル、最小ベロシティ、パッドの割り当てを別々に設定できます。機種の割り当てはメーカーの公式の資料から作り、実機でまだ確かめていない機種には BETA の印を付けています（[対応している機種](docs/drum-models.md)）。持っている機種は「叩いて確かめる」で、パッド・リム・エッジ・ハイハットの開け閉めを 1 か所ずつ叩き、表のとおりのノートが届くかを確かめられます。
- **叩いて割り当て**　画面の指示に合わせてパッドを順に叩くだけで、割り当てが終わります。
- ハイハットの開き具合（CC4）、シンバルのチョーク、スネアのヘッド・リム・クロススティックを読み取ります。
- **リムショットとクロススティック**　DTX にはリムのレーンが無いので、譜面のスネアの音の名前（名前で分からなければ音そのもの）から見分けます。クロススティックはチップに斜めの棒、リムショットはチップの両端に印が付き、ヘッドや違う叩き方で叩いたときは小さな札で知らせます。判定は変わりません。クロススティックを使わない人は「クロスはリムでも可」を ON にできます。
- **スプラッシュ・チャイナ・カウベル・クラップなど**　ドラムのレーンに無い音は、譜面では普通のレーンに置かれていることがよくあります。こうした音を音の名前から見分けます。スプラッシュ・チャイナ・カウベルは、置かれたレーンのパッドか、割り当てたパッドで叩きます（スプラッシュとチャイナは追加のシンバルに割り当てるのがおすすめです）。クラップ・タンバリン・シェイカーなどは自動で鳴ります。こうした音がある曲では、読み込み画面に見つかった音が並び、音ごとに叩くか自動かを選べます。「次からは聞かずにこの設定で始める」を ON にすれば、次からはすぐに始まります。
- ツインペダル用の左バスドラムに対応しています。表示方法は 4 種類から選べます。
- **Roland の V71・V51・V31**　簡易設定で、曲ごとに音源のキットを決められます。曲の読み込み中にそのキットに切り替え、選曲画面に戻ると元のキットに戻します。キットを選ぶと、音源で短いフレーズを鳴らして音を確かめられます。
- 音量ミキサー（全体・BGM・叩いた音・メトロノーム・効果音）も備えています。

<p align="center"><img src="docs/readme/shots/special-sounds.ja.jpg" width="720" alt="特殊な音のある曲の読み込み画面。右の枠にスプラッシュ（LC に 8 個、叩く）、カウベル（RD に 12 個、叩く）、クラップ（SD に 6 個、自動）、「次からは聞かずにこの設定で始める」の切り替え、「この設定で始める」のボタン"><br><sub>スプラッシュやカウベル、クラップのある曲では、始める前にどれを叩くか選べます。</sub></p>

## アップデート

<p align="center"><img src="docs/readme/update.ja.svg" width="960" alt="アップデートの流れ。1. タイトルメニューの下にお知らせが出る。2. 遊びながらダウンロードし、進み具合は画面の隅に表示。3. 「再起動してアップデート」を選ぶ。4. 完了。設定もプレイ記録もそのまま"></p>

新しいバージョンが出ると、タイトルメニューの下に表示されます（Windows で Setup.exe からインストールした場合）。選ぶと遊びながらダウンロードし、再起動すると新しいバージョンに切り替わります。設定やプレイ記録はそのまま残ります。

知らせるのは、初めは大きなアップデート（0.15 → 0.16 など）だけで、アップデート先はいつも最新のバージョンです。小さなアップデート（0.15.3 → 0.15.4 など）も知りたいときは、設定の「全般」で「小さなアップデートも知らせる」を ON にするか、「アップデートを確認」でいつでも確認できます。

## よくある質問

<details>
<summary><b>DTXManiaNX や DTXMania は必要ですか？</b></summary>

必要ありません。画面の画像や効果音も含めて、必要なものはすべてインストーラーに入っています。曲だけ用意してください。DTXManiaNX と同じ PC に入れて併用することもできます。DTXManiaST が DTXManiaNX の設定や記録を書き換えることはありません。
</details>

<details>
<summary><b>DTXManiaNX で遊んでいる曲や記録は使えますか？</b></summary>

使えます。DTXManiaNX と同じ曲フォルダ（または DTXManiaNX のフォルダごと）を追加してください。曲の読み込み時に、DTXManiaNX の `score.ini` から自己ベスト（達成率・スコア・進み具合のバー）を一度だけ読み込むので、ランプ・ランク・スキルもこちらに表示されます。チップごとの結果は `score.ini` に入っていないため、苦手の分析は DTXManiaST で遊んだ分から始まります。

設定を一からやり直さずに済むよう、Config の「全般」にある **「他の DTXMania から引き継ぐ」** で、DTXManiaNX・DTXManiaXG・DTXMania（フォルダ、`.exe`、ショートカットのどれか）の設定を読み込めます。パッドと MIDI の割り当て、曲フォルダ、譜面の速さなど、読み込むものは選べて、読み込む前の状態にも戻せます。
</details>

<details>
<summary><b>画面が英語で表示されます</b></summary>

初めて起動したときは英語の画面になります。**Config** →「General」→「Language」で「日本語」を選んでください。メニューやメッセージが日本語に切り替わります（曲名やスキンの絵に描かれた文字はそのままです）。
</details>

<details>
<summary><b>ギターやベースは遊べますか？</b></summary>

遊べません。DTXManiaST はドラム専用です。ギターやベースは DTXManiaNX で遊んでください。
</details>

<details>
<summary><b>ASIO や排他モードには対応していますか？</b></summary>

まだ対応していません。Windows では WASAPI の共有モードで音を出しているため、ASIO と比べて音が少し遅れて聞こえることがあります。曲と叩くタイミングのずれは、Config の「タイミング」の補正で合わせられます。
</details>

<details>
<summary><b>macOS や Linux で使うには？</b></summary>

macOS 版と Linux 版は自動テストで確かめているだけで、実機で遊んでの確認はまだです。試した方は、結果を [Issue](https://github.com/check5004/DTXManiaST/issues) で教えていただけると助かります。

[リリースページ](https://github.com/check5004/DTXManiaST/releases/latest)から OS に合った `.tar.gz` をダウンロードして展開します。macOS ではアプリに署名していないため、初回起動の前に、展開したフォルダで `xattr -d com.apple.quarantine dtxmaniast` を実行してください。Linux では ALSA（`libasound2`）が必要です。自動アップデートは Windows 版だけの機能です。
</details>

<details>
<summary><b>譜面の動画（#AVI）は再生できますか？</b></summary>

Windows 版なら再生できます。Windows の Media Foundation を使って、レーンの後ろに流します（MP4 の H.264、AVI の Xvid・DivX など）。macOS 版・Linux 版はまだ対応していません。
</details>

<details>
<summary><b>設定や記録はどこに保存されますか？</b></summary>

Windows では `%APPDATA%\DTXManiaST` に保存されます（設定の `config.toml`、チップ 1 つ 1 つまで残るプレイ記録の `records.sqlite`、ログの `dtxmaniast.log`）。アップデートや再インストールをしても消えません。DTXmaniaNXT という名前だったころから使っている場合は、初めて起動したときに `%APPDATA%\DTXmaniaNXT` のフォルダが中身ごと `DTXManiaST` に名前を変えて引き継がれます。アンインストールは Windows の「設定」→「アプリ」から行えます。このときも設定と記録は残ります。
</details>

<details>
<summary><b>自分で譜面を作りたいときは？</b></summary>

同じ作者による、ブラウザで使える無料のドラム譜面エディタ [DTX Web Editor](https://github.com/check5004/dtx-mania-web-editor) をどうぞ。設定の「曲」→「譜面エディタを開く」からも開けます。保存した曲フォルダは、DTXManiaST でも DTXMania でもそのまま遊べます。直した譜面は「曲を再読み込み」で一覧に反映されます。
</details>

<details>
<summary><b>うまく動かないときは？</b></summary>

[Issue](https://github.com/check5004/DTXManiaST/issues) でお知らせください。上のフォルダにある `dtxmaniast.log` を添えていただけると助かります。
</details>

**詳しい使い方**（設定項目の一覧、練習モードのルール、保存されるファイルなど）は [docs/guide.ja.md](docs/guide.ja.md) にまとめています。

## クレジットと権利

DTXManiaST は**非公式のファンメイド作品**です。2000 年から続く DTXMania と、その派生版を作り育ててきた方々の積み重ねがあってこそ生まれました。DTXMania に関わってきたすべての皆さまに感謝します。

DTXManiaST は DTXMania・DTXManiaNX の開発者の方々とは関係がなく、公認を受けたものでもありません。DTXManiaST についてのご質問や不具合は、それぞれの開発者の方ではなく、このリポジトリの [Issue](https://github.com/check5004/DTXManiaST/issues) にお寄せください。

<p align="center"><img src="docs/readme/lineage.ja.svg" width="960" alt="DTXMania と派生版。DTXMania（FROM・DTXMania Group、2000 年〜）から DTXManiaXG verK（kairera0467）、DTXManiaNX（limyz・fisyher）、DTXManiaNX v2.0（BocuD）へと、それぞれ前のプロジェクトからフォークして続いている。DTXManiaST はこの流れの外にある非公式のサイドプロジェクトで、ソースコードは新規。画面の配置は v2.0 にならい、スキンは v2.0 の画像と効果音から始めて、今はすべて自前の素材"></p>

### DTXMania と派生版

| プロジェクト | 作者 | 説明 |
| --- | --- | --- |
| [DTXMania](https://dtxmania.net/) | FROM | DTXMania の本家で、DTX 形式の生みの親です。2000 年から公開され、現在も開発が続いています（DTXMania 4）。サイトの著作権表示は「© 2000 FROM / Kenji yamazaki」、使用許諾書の著作権表示は「Copyright (C) 2000 2010 DTXMania Group」です。 |
| [DTXMania（OSDN）](https://osdn.net/projects/dtxmania) | yyagi | OSDN で開発されていた DTXMania です。DTX 形式を解説した [Wiki](https://osdn.net/projects/dtxmania/wiki/DTX%20data%20format) もここにあります。 |
| [DTXManiaXG verK](https://osdn.net/projects/dtxmaniaxg-verk) | kairera0467 | DTXManiaNX のフォーク元です。 |
| [DTXManiaNX](https://github.com/limyz/DTXmaniaNX) | limyz / fisyher | このリポジトリは、GitHub 上でこれをフォークしています。 |
| [DTXManiaNX v2.0](https://github.com/BocuD/DTXmaniaNX) | BocuD | DTXManiaST の画面の配置は、このバージョンにならっています。スキンも、このバージョンのスキンから始めました（今はすべて自前の素材に置き換え済み）。 |
| [DTXMania AL](http://senamih.com/dtxal) | Sena | DTXManiaNX の README で、ほかの派生版と並んで紹介されている派生版です。 |

プロジェクト名と並び順は、DTXManiaNX の README と各プロジェクトのページに合わせています。誤りがあれば [Issue](https://github.com/check5004/DTXManiaST/issues) でお知らせください。

### このリポジトリの中身

- **ソースコード**（`main` ブランチ）は、このプロジェクトのために Rust で新しく書いたもので、DTXMania・DTXManiaNX のコードは含んでいません。ただ、DTX の読み方から判定、画面の配置まで、多くのふるまいはこれらのプロジェクトを参考にして合わせていて、これらがなければ作れませんでした。ライセンスは [MIT](LICENSE) です。
- **スキン**（`assets/skin`。画面の画像と効果音）は、DTXManiaNX v2.0 のスキンから始めました。アプリに入れるものをすべて自分たちのライセンスで配れるよう、3 つの段階で**すべて DTXManiaST のために作った素材に置き換えています**。ファイル名と配置は v2.0 のままで、アプリに埋め込んでいます。ファイルごとの内訳は [assets/README.md](assets/README.md) にあります。

  | 段階 | 範囲 | 状態 |
  | --- | --- | --- |
  | 1 | KONAMI の「GITADORA」の絵やロゴが入っていた画像（背景、タイトルのロゴ、シャッター、STAGE FAILED、ランクなど） | DTXManiaST のために作った素材に**置き換え済み**（23 ファイル）。使っていなかったものは削除 |
  | 2 | 効果音とボイス | DTXManiaST のために作った音に**置き換え済み**（25 ファイル）。使っていなかったものは削除 |
  | 3 | そのほかの画像（レーン、チップ、パッド、判定の文字、数字、ゲージ、選曲の帯、並べ替えのアイコンなど） | DTXManiaST のために作った素材に**置き換え済み**（116 ファイル）。使っていなかったものは削除 |

  - **自前の素材**は [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/deed.ja) です。使うときは「DTXManiaST」と表記してください。ただし、**ボイスは扱いが異なります**（下を参照）。
    - 画像（段階 1）: 画像生成 AI（OpenAI の GPT Image 2.6 Sunburst を OpenRouter 経由で使用）で絵を作り、切り抜き・縮小・文字入れ（IPA ゴシックと Inter）をしています。生成の指示文は `tools/skin/prompts.json` にあり、既存のゲームや製品の名前は入れていません。
    - 画像（段階 3）: ほとんどは `tools/skin/build_stage3.py` で図形とフォント（Rubik Spray Paint と Inter。どちらも SIL Open Font License）から描きました。結果の文字、並べ替えのアイコン、練習の合格のメダルは、同じ画像生成 AI で作った 2 枚の絵から切り出しています。
    - 操作音: `tools/skin/ui_sounds.py` で合成しました。
    - タイトル曲と、クリア・フルコンボ・開始・読み込み中などの短い曲: Google の音楽生成モデル Lyria 3（OpenRouter 経由）で作りました。指示文に既存の曲や演奏者の名前は入れていません。Lyria の出力には、耳では聞こえない透かし（SynthID）が入っています。
    - ボイス（難易度や並べ替えの読み上げと、短い曲に重ねた声）: **VOICEVOX:春日部つむぎ**。CC BY 4.0 も MIT ライセンスも適用されず、[VOICEVOX の利用規約](https://voicevox.hiroshiba.jp/term/)と[春日部つむぎの利用規約](https://tsumugi-official.studio.site/rule)に従います。DTXManiaST の中で鳴らすためのものなので、取り出してほかの作品に使ったり、配布したりしないでください。アプリでも、Config の「全般」にある「クレジット」に表示しています。
  - **過去のリリース**には、DTXManiaNX v2.0 のスキン（[BocuD/DTXmaniaNX](https://github.com/BocuD/DTXmaniaNX) のタグ `V2.0.0-20260121-5` にある `Runtime/System` フォルダ）のファイルが残っています。段階 1 の画像は 0.8.0 まで、音は 0.9.1 まで、段階 3 の画像は 0.10.0 までのリリースで、過去のコミットも同じです。これらを DTXManiaST に入れて配ったのはこちらの判断で、その責任はこちらにあります。これらのファイルには MIT ライセンスも CC BY 4.0 も適用されません。権利は元の制作者にありますが、絵ごとの制作者の記録は残っていません。DTXManiaNX のリポジトリにはライセンスファイルがなく、上流に含まれている DTXMania の使用許諾書（`Runtime/Licenses/dtxmania.txt`、MIT ライセンスと同等の内容）は DTXMania 本体のソフトウェアを対象としたもので、これらのファイルには及びません。
- **アプリのアイコン**は、DTXManiaNX の `dtx.ico`（DTXMania から受け継がれてきたアイコン）を下敷きに、並びはそのままで画像生成で電子ドラムの絵として描き直し、「DTX」の文字を「ST」にしたものです。元の絵にもとづくので、こちらも MIT ライセンスの対象外です。
- **`master` ブランチ**には、参考として上流の C# 版 DTXManiaNX のコードを残しています。このリポジトリのライセンスは適用されません。

### 商標について

「GITADORA」は株式会社コナミデジタルエンタテインメントの商標です。画面の配置は KONAMI の「GITADORA」シリーズにならっています。0.8.0 までの同梱スキンには、「GITADORA FUZZ-UP」の絵やロゴがそのまま入った画像がありましたが、段階 1 ですべて置き換えました。0.10.0 までは、v2.0 のスキンから引き継いでいたほかの画像にも GITADORA の画風のものがありましたが、段階 3 で自前の素材に置き換えました。DTXManiaST は KONAMI とは一切関係がなく、KONAMI や DTXMania・DTXManiaNX の開発者による公認を受けたものでもありません。

**権利者の方で、修正や削除をご希望のものがありましたら、[Issue](https://github.com/check5004/DTXManiaST/issues) でお知らせください。速やかに対応します。**

### その他のクレジット

- ボイス: **VOICEVOX:春日部つむぎ**（[VOICEVOX](https://voicevox.hiroshiba.jp/)）
- XA 形式の音声のデコードは、[bjxa](https://github.com/dridi/bjxa) のマニュアル `bjxa(5)` にある形式の解説をもとに実装しました。コードは流用していません。
- [wgpu](https://wgpu.rs/)・[egui](https://github.com/emilk/egui)・[winit](https://github.com/rust-windowing/winit)・[cpal](https://github.com/RustAudio/cpal)・[midir](https://github.com/Boddlnagg/midir)・[Symphonia](https://github.com/pdeljanov/Symphonia)・[rusqlite](https://github.com/rusqlite/rusqlite)・[timestretch](https://github.com/robmorgan/timestretch-rs)・[Velopack](https://velopack.io/) などのオープンソースソフトウェアを使用しています。各ライセンスは `THIRD-PARTY-LICENSES.html` に記載しています。このファイルはアプリと一緒に入っていて（Windows はインストール先のフォルダ、macOS・Linux は配布ファイルの中）、[リリース](https://github.com/check5004/DTXManiaST/releases)ごとにも添付しています。
- 姉妹プロジェクト：ドラム譜面エディタ [DTX Web Editor](https://github.com/check5004/dtx-mania-web-editor)

### 画像について

スクリーンショットと動画は開発中のビルドで撮影したため、配布中のバージョンとは細部が異なる場合があります。画面はすべて自前の素材に置き換えた今のスキンで、日本語の表示で撮っています（英語の README には英語の画面を載せています）。画像に出てくる曲はすべてデモ用で、実在の曲ではありません。「Neon Skyline」は DTX Web Editor のオリジナルのデモ曲で、それ以外の曲名は、その譜面を複製して架空の名前を付けたものです。表示されている記録も、撮影用に用意したものです。

## 開発者向け

Cargo のワークスペース構成です。Rust（stable）があればビルドできます（Linux では `libasound2-dev` も必要です）。

```sh
cargo run -p dtxmaniast                        # タイトル画面から起動
cargo run -p dtxmaniast -- path/to/song.dtx    # 指定した譜面をすぐに遊ぶ
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
cargo test --all
```

`DTXMANIAST_AUTOPLAY=1` を付けて起動すると、すべてのチップを自動で叩きます（画面の確認用）。

| ディレクトリ | 内容 |
| --- | --- |
| `crates/dtx` | DTX の読み込み（文字コード判定、ヘッダ、チップ、BPM と小節長からの時刻計算） |
| `crates/engine` | 判定、音声と MIDI の時計、電子ドラムの入力の正規化、苦手の分析、練習のループ |
| `crates/library` | 曲フォルダの読み込み（`set.def`・`box.def`）と、選曲画面の並べ替え |
| `crates/records` | プレイ記録（SQLite） |
| `crates/nx` | DTXManiaNX のフォルダの読み込み（`Config.ini`・`score.ini`） |
| `crates/video` | 譜面の動画（#AVI）。Windows では Media Foundation を使用 |
| `crates/i18n` | 画面に出す英語と日本語の文 |
| `crates/drum_module` | 電子ドラムの音源と MIDI でやり取りする部分（Roland V71・V51・V31 の SysEx、番地表、書き換えた値の書き戻し） |
| `crates/app` | アプリ本体（winit + wgpu + egui、cpal、midir）。スキンを DTXManiaNX v2.0 と同じ座標で描画 |
| `assets/skin` | 同梱しているスキン。絵も音もすべて自前の素材（[クレジットと権利](#クレジットと権利)を参照） |
| `tools/skin` | 新しいスキンの素材（絵と音）の生成の指示文と組み立て |
| `testdata/charts` | テスト用の譜面と、手計算で確かめた正解データ |

- 判定は画面のフレームではなく、MIDI の受信時刻と音声の再生位置で行います。
- DTX の解釈は、上流の DTXMania の挙動と [DTX Web Editor](https://github.com/check5004/dtx-mania-web-editor) の `src/dtx` に合わせています。解釈を変えたときは、`testdata/charts` に譜面と正解データを追加してください。
- リリース：`main` の `Cargo.toml` の `version` を上げると、Release ワークフローがインストーラー・自動アップデート用のファイル・macOS／Linux 版を作成します。手順は [docs/releasing.md](docs/releasing.md) を参照してください。
- README の図：アニメーション SVG は `python3 tools/readme/make_svgs.py` で生成します（標準ライブラリのみ、英語版と日本語版）。演奏の動画は、`tools/readme/player.py` で譜面どおりにキー入力を送って撮影しています。

PR はフォーク元の上流ではなく、このリポジトリ（check5004/DTXManiaST）の `main` に向けて出してください。

## ライセンス

`main` ブランチのソースコードは [MIT ライセンス](LICENSE)です。`assets/skin` のスキン（自前の素材は CC BY 4.0。ただしボイスは VOICEVOX と春日部つむぎの規約に従います）、`assets/icon` のアイコン、`master` ブランチにある上流のコードには適用されません（[クレジットと権利](#クレジットと権利)を参照）。
