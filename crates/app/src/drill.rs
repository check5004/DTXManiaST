//! 基礎練習（ドリル）を演奏につなぐ部分。型と段とまとめ方は `engine::drill` が決め、
//! ここでは画面に出す名前、演奏中のクリックと手順、記録の読み方を受け持つ。
//!
//! ドリルは作った譜面（DTX の文字）をふつうの演奏と同じ判定に流す。記録の譜面のパスは `drill:<id>` で、
//! 曲のフォルダのファイルとは重ならない。スコアとスキルには入れない。

use std::path::PathBuf;

use dtx::{DrumLane, TempoMap};
use engine::drill::{Category, Drill, Hand, MANY_MISSES, PatternNote, Run, Summary, Way};
use engine::judge::Judgement;
use engine::practice_way::{Blindfold, Hide};
use i18n::{t, tf};

/// 右手と左手の色（音符の横の文字、結果のずれ）
pub const RIGHT_COLOR: egui::Color32 = egui::Color32::from_rgb(0xFF, 0x96, 0x46);
pub const LEFT_COLOR: egui::Color32 = egui::Color32::from_rgb(0x5A, 0xBE, 0xFF);
/// アクセントの色（音符の > の印、強さの棒）
pub const ACCENT_COLOR: egui::Color32 = egui::Color32::from_rgb(0xFF, 0xB8, 0x40);

/// 記録に使う譜面のパスの頭
pub const PATH_PREFIX: &str = "drill:";

/// ドリルの記録の譜面のパス
pub fn chart_path(drill: &Drill) -> PathBuf {
    PathBuf::from(format!("{PATH_PREFIX}{}", drill.id))
}

/// 記録の譜面のパスからドリルを引く（ドリルでなければ None）
pub fn of_path(path: &std::path::Path) -> Option<&'static Drill> {
    let s = path.to_str()?;
    Drill::find(s.strip_prefix(PATH_PREFIX)?)
}

/// ドリルの名前
pub fn name(d: &Drill) -> &'static str {
    match d.id {
        // タイミング
        "quarter" => t("Quarter Notes", "4 分音符"),
        "eighth" => t("8th Notes", "8 分音符"),
        "sixteenth" => t("16th Notes", "16 分音符"),
        "triplet" => t("Triplets", "3 連符"),
        "upbeat" => t("Upbeats", "裏拍"),
        "sixteenth_e" => t("16th Offbeats (e)", "16 分の 2 つ目だけ"),
        "sixteenth_a" => t("16th Offbeats (a)", "16 分の 4 つ目だけ"),
        "dotted_sixteenth" => t("Dotted 8th + 16th", "付点 8 分と 16 分"),
        "sixteenth_dotted" => t("16th + Dotted 8th", "16 分と付点 8 分"),
        "dotted_eighths" => t("Dotted 8ths Across the Bar", "付点 8 分の連続"),
        "quarter_triplet" => t("Quarter-Note Triplets", "2 拍 3 連"),
        "swung_eighths" => t("Swung 8ths", "ハネた 8 分"),
        "quintuplet" => t("Quintuplets", "5 連符"),
        "sextuplet" => t("Sextuplets", "6 連符"),
        "subdivisions" => t("Subdivision Ladder", "4・8・3 連・16 の切り替え"),
        "eighth_sixteenth" => t("8ths to 16ths", "8 分と 16 分の切り替え"),
        "triplet_sixteenth" => t("Triplets to 16ths", "3 連と 16 分の切り替え"),
        // ルーディメンツ
        "single_stroke" => t("Single Stroke Roll", "シングルストローク"),
        "double_stroke" => t("Double Stroke Roll", "ダブルストローク"),
        "triple_stroke" => t("Triple Stroke Roll", "トリプルストローク"),
        "five_stroke" => t("Five Stroke Roll", "5 ストロークロール"),
        "six_stroke" => t("Six Stroke Roll", "シックスストローク"),
        "seven_stroke" => t("Seven Stroke Roll", "7 ストロークロール"),
        "nine_stroke" => t("Nine Stroke Roll", "9 ストロークロール"),
        "paradiddle" => t("Paradiddle", "パラディドル"),
        "inverted_paradiddle" => t("Inverted Paradiddle", "インバーテッドパラディドル"),
        "reverse_paradiddle" => t("Reverse Paradiddle", "リバースパラディドル"),
        "double_paradiddle" => t("Double Paradiddle", "ダブルパラディドル"),
        "triple_paradiddle" => t("Triple Paradiddle", "トリプルパラディドル"),
        "paradiddle_diddle" => t("Paradiddle-diddle", "パラディドルディドル"),
        "paradiddle_triplets" => t("Paradiddle Triplets", "3 連のパラディドル"),
        "single_stroke_four" => t("Single Stroke Four", "シングルストローク 4"),
        "single_stroke_seven" => t("Single Stroke Seven", "シングルストローク 7"),
        "double_triplets" => t("Double Strokes in Triplets", "3 連のダブルストローク"),
        // アクセント
        "accent_eighths" => t("Accents on the Beat", "8 分の表にアクセント"),
        "accent_upbeats" => t("Accents on the Upbeats", "8 分の裏にアクセント"),
        "accent_sixteenth_1" => t("16ths: Accent on 1", "16 分の 1 つ目にアクセント"),
        "accent_sixteenth_2" => t("16ths: Accent on e", "16 分の 2 つ目にアクセント"),
        "accent_sixteenth_3" => t("16ths: Accent on &", "16 分の 3 つ目にアクセント"),
        "accent_sixteenth_4" => t("16ths: Accent on a", "16 分の 4 つ目にアクセント"),
        "accent_moving" => t("Moving Accent", "アクセント移動"),
        "accent_triplets" => t("Triplets: Accent on 1", "3 連の頭にアクセント"),
        "accent_threes" => t("Accents in Threes", "3 つおきのアクセント"),
        "accent_doubles" => t("Accented Doubles", "ダブルストロークの頭にアクセント"),
        "hats_accent_upbeats" => t("Hi-Hat Upbeat Accents", "ハイハットの裏にアクセント"),
        // ビート
        "eight_beat_basic" => t("Basic 8-Beat", "8 ビート（基本）"),
        "eight_beat" => t("8-Beat: Kick on 3&", "8 ビート：3 拍目の裏にバスドラ"),
        "kick_and_of_2" => t("8-Beat: Kick on 2&", "8 ビート：2 拍目の裏にバスドラ"),
        "kick_and_of_4" => t("8-Beat: Kick on 4&", "8 ビート：4 拍目の裏にバスドラ"),
        "kick_sixteenth" => t("8-Beat: 16th Kicks", "8 ビート：16 分のバスドラ"),
        "quarter_hats" => t("Quarter-Note Hi-Hat", "4 分のハイハット"),
        "sixteen_beat" => t("16-Beat", "16 ビート"),
        "sixteen_beat_kick" => t("16-Beat: Busy Kick", "16 ビート：バスドラ多め"),
        "sixteen_one_hand" => t("One-Hand 16-Beat", "片手の 16 ビート"),
        "half_time" => t("Half-Time", "ハーフタイム"),
        "two_beat" => t("Two-Beat", "2 ビート"),
        "snare_every_beat" => t("Snare on Every Beat", "スネアの 4 つ打ち"),
        "four_on_the_floor" => t("Four on the Floor", "4 つ打ち"),
        "shuffle" => t("Shuffle", "シャッフル"),
        "hand_foot_triplet" => t("Hand-Foot Triplets", "手足の 3 連"),
        // ジャンル
        "funk_ghost" => t("Funk with Ghost Notes", "ファンク（ゴーストノート）"),
        "linear" => t("Linear Groove", "リニア"),
        "disco" => t("Disco", "ディスコ"),
        "hip_hop" => t("Hip-Hop", "ヒップホップ"),
        "half_time_shuffle" => t("Half-Time Shuffle", "ハーフタイムシャッフル"),
        "twelve_eight" => t("12/8 Ballad", "12/8 のバラード"),
        "one_drop" => t("One Drop", "ワンドロップ（レゲエ）"),
        "bossa_nova" => t("Bossa Nova", "ボサノバ"),
        "samba" => t("Samba", "サンバ"),
        "jazz_ride" => t("Jazz Ride", "ジャズのライド"),
        "jazz_comping" => t("Jazz Comping", "ジャズのコンピング"),
        "drum_and_bass" => t("Drum and Bass", "ドラムンベース"),
        "blast_beat" => t("Blast Beat", "ブラストビート"),
        // タム回しとフィル
        "toms_eighths" => t("Around the Toms: 8ths", "タム回し（8 分）"),
        "toms_sixteenths" => t("Around the Toms: 16ths", "タム回し（16 分）"),
        "toms_upward" => t("Toms Going Up", "タム回し（下から上へ）"),
        "toms_triplets" => t("Around the Toms: Triplets", "タム回し（3 連）"),
        "toms_sextuplets" => t("Around the Toms: Sextuplets", "タム回し（6 連）"),
        "snare_and_toms" => t("Snare and Toms", "スネアとタムの行き来"),
        "rll_fill" => t("RLL Fill", "RLL のフィル"),
        "hand_hand_foot" => t("Hand-Hand-Foot Fill", "手・手・足のフィル"),
        "fill_one_beat" => t("Groove + 1-Beat Fill", "ビートと 1 拍のフィル"),
        "fill_two_beats" => t("Groove + 2-Beat Fill", "ビートと 2 拍のフィル"),
        "fill_four_bars" => t("3 Bars + 1-Bar Fill", "3 小節のビートと 1 小節のフィル"),
        // 足
        "kick_eighths" => t("8th-Note Kicks", "バスドラの 8 分"),
        "kick_upbeats" => t("Kick on the Upbeats", "バスドラの裏拍"),
        "kick_doubles" => t("Kick Doubles", "バスドラの 16 分 2 つ"),
        "hihat_foot" => t("Hi-Hat Foot on the Beat", "ハイハットペダルで 4 分"),
        "hihat_foot_2_4" => t("Hi-Hat Foot on 2 and 4", "ハイハットペダルを 2・4 拍で"),
        "kick_and_hihat_foot" => t("Kick and Hi-Hat Foot", "バスドラとハイハットペダル"),
        "double_bass_eighths" => t("Double Bass: 8ths", "ツーバスの 8 分"),
        "double_bass_triplets" => t("Double Bass: Triplets", "ツーバスの 3 連"),
        "double_bass_sixteenths" => t("Double Bass: 16ths", "ツーバスの 16 分"),
        "gallop" => t("Gallop", "ギャロップ"),
        // シンバルとハイハット
        "open_hihat_four" => t("Open Hi-Hat on 4&", "4 拍目の裏でオープン"),
        "open_hihat_upbeats" => t("Open Hi-Hat on the Upbeats", "裏拍でオープン"),
        "ride_and_crash" => t("Ride with a Crash on 1", "ライドと頭のクラッシュ"),
        "hats_to_ride" => t("Hi-Hat to Ride", "ハイハットとライドの持ち替え"),
        "left_right_crash" => t("Left and Right Crash", "左右のクラッシュ"),
        "crash_every_beat" => t("Crash on Every Beat", "クラッシュの 4 つ打ち"),
        "kicks_and_crashes" => t("Hits with Crash and Kick", "キメ（クラッシュとバスドラ）"),
        // 拍子とポリリズム
        "waltz" => t("Waltz (3/4)", "ワルツ（3/4）"),
        "three_four" => t("3/4 Groove", "3/4 のビート"),
        "six_eight" => t("6/8 Groove", "6/8 のビート"),
        "five_four" => t("5/4 Groove", "5/4 のビート"),
        "seven_eight" => t("7/8 Groove (2+2+3)", "7/8 のビート（2+2+3）"),
        "three_against_two" => t("3 Against 2", "3 対 2"),
        "four_against_three" => t("4 Against 3", "4 対 3"),
        "triplets_over_kick" => t("Triplets over Quarter Kicks", "4 分のバスドラに 3 連"),
        "dotted_quarter_kick" => t("Dotted-Quarter Kicks", "付点 4 分のバスドラ"),
        // 体内時計
        "gap_1" => t(
            "Gap Click (Every Other Bar)",
            "1 小節おきにクリックが消える",
        ),
        "gap_2" => t("Gap Click (2 Bars)", "2 小節ごとにクリックが消える"),
        "gap_4" => t("Gap Click (4 Bars)", "4 小節ごとにクリックが消える"),
        "gap_long" => t("Gap Click (6 Bars)", "クリックが 6 小節消える"),
        "groove_gap" => t("8-Beat with Gap Click", "8 ビートでクリックが消える"),
        "click_two_four" => t("Click on 2 and 4", "クリックは 2・4 拍目だけ"),
        "click_one" => t("Click on 1 Only", "クリックは 1 拍目だけ"),
        "click_upbeats" => t("Click on the Upbeats", "クリックは裏拍"),
        _ => d.id,
    }
}

/// 何の練習かのひとこと（基礎練習の画面の名前の下）。教本の説明にはせず、ねらいかコツを 1 行で
pub fn about(d: &Drill) -> &'static str {
    match d.id {
        // タイミング
        "quarter" => t(
            "Land right on the click. The base of everything.",
            "クリックとぴったり重ねる。すべての基本です",
        ),
        "eighth" => t(
            "Alternate hands and keep both sides even.",
            "左右交互に。両手の音の大きさと間隔をそろえる",
        ),
        "sixteenth" => t(
            "Keep the spacing even as the tempo climbs.",
            "左右交互の 16 分。速くなっても間隔を均等に",
        ),
        "triplet" => t(
            "Three per beat. The beat lands on alternating hands.",
            "1 拍を 3 つに。拍の頭が右手と左手で入れ替わる",
        ),
        "upbeat" => t(
            "Play only the &s. Feel the space between clicks.",
            "拍の裏だけを叩く。クリックとクリックの間を感じる",
        ),
        "sixteenth_e" => t(
            "Only the \"e\". Count the beat in your head.",
            "16 分の 2 つ目だけ。拍の頭は心の中で数える",
        ),
        "sixteenth_a" => t(
            "Only the \"a\". Don't rush into the next beat.",
            "16 分の 4 つ目だけ。次の拍に早く入りすぎない",
        ),
        "dotted_sixteenth" => t(
            "Long-short bounce. Keep the 16th from drifting.",
            "長い・短いの跳ねるリズム。短い音を遅らせない",
        ),
        "sixteenth_dotted" => t(
            "Short-long. Don't let the first two run together.",
            "短い・長いの形。前の 2 つがつぶれないように",
        ),
        "dotted_eighths" => t(
            "Dotted 8ths cycle over three bars. Don't lose the beat.",
            "3 小節で一回りする。拍の頭を見失わない",
        ),
        "quarter_triplet" => t(
            "Three even notes across two beats.",
            "2 拍に 3 つを均等に。キメやフィルでよく出る",
        ),
        "swung_eighths" => t(
            "The bounce in jazz and shuffles.",
            "3 連の 1 つ目と 3 つ目。ジャズやシャッフルのハネ",
        ),
        "quintuplet" => t(
            "Five per beat. Get used to an odd split.",
            "1 拍に 5 つ。数えにくい割り方に慣れる",
        ),
        "sextuplet" => t(
            "Six per beat. The base of fast fills.",
            "1 拍に 6 つ。速いフィルの土台になる",
        ),
        "subdivisions" => t(
            "Quarters, 8ths, triplets, 16ths, all at one tempo.",
            "4 分・8 分・3 連・16 分と細かく。テンポは同じまま",
        ),
        "eighth_sixteenth" => t(
            "A bar of each. Don't rush the switch.",
            "1 小節ずつ切り替え。16 分に入るときに走らない",
        ),
        "triplet_sixteenth" => t(
            "Close in speed, but keep them clearly apart.",
            "似た細かさの 2 つを、はっきり叩き分ける",
        ),
        // ルーディメンツ
        "single_stroke" => t(
            "RLRL. Match both hands in volume and spacing.",
            "RLRL の連打。左右の大きさと間隔をそろえる",
        ),
        "double_stroke" => t(
            "RRLL. Keep the second stroke as strong as the first.",
            "RRLL。2 打目が弱くならないように",
        ),
        "triple_stroke" => t(
            "Three per hand. The lead hand switches every beat.",
            "同じ手で 3 つずつ。拍ごとに右手と左手が入れ替わる",
        ),
        "five_stroke" => t(
            "Two doubles into an accent. The basic short roll.",
            "ダブル 2 つからアクセント。短いロールの基本",
        ),
        "six_stroke" => t(
            "Accents around doubles. A handy fill sticking.",
            "アクセントでダブルをはさむ。フィルで使いやすい",
        ),
        "seven_stroke" => t(
            "Three doubles into an accent.",
            "ダブル 3 つからアクセント。ロールを長く保つ",
        ),
        "nine_stroke" => t(
            "Four doubles into an accent. Stay even to the end.",
            "ダブル 4 つからアクセント。最後まで粒をそろえる",
        ),
        "paradiddle" => t(
            "RLRR LRLL. The switch opens up fills and hi-hat parts.",
            "RLRR LRLL。手の入れ替えがフィルや刻みに生きる",
        ),
        "inverted_paradiddle" => t(
            "The double moves to the middle: RLLR LRRL.",
            "真ん中で同じ手が続く形（RLLR LRRL）",
        ),
        "reverse_paradiddle" => t(
            "The double comes first: RRLR LLRL.",
            "同じ手が先に続く形（RRLR LLRL）",
        ),
        "double_paradiddle" => t(
            "RLRLRR. A paradiddle stretched over triplets.",
            "RLRLRR。3 連の流れで手を入れ替える",
        ),
        "triple_paradiddle" => t(
            "A long run of singles, then the switch.",
            "長い交互のあとで手を入れ替える",
        ),
        "paradiddle_diddle" => t(
            "RLRRLL. Great around the toms.",
            "RLRRLL。タム回しと組み合わせやすい",
        ),
        "paradiddle_triplets" => t(
            "Paradiddles in triplets. The accent keeps shifting.",
            "パラディドルを 3 連で。アクセントの位置がずれていく",
        ),
        "single_stroke_four" => t(
            "Four quick singles. A classic fill phrase.",
            "速い 4 打。フィルの決まった形",
        ),
        "single_stroke_seven" => t(
            "Seven quick singles. Great for ending a fill.",
            "速い 7 打。フィルの締めに",
        ),
        "double_triplets" => t(
            "Doubles over triplets. The beat lands on alternating hands.",
            "3 連にダブルを乗せる。拍の頭が左右で入れ替わる",
        ),
        // アクセント
        "accent_eighths" => t(
            "Loud on the beat, soft on the &. Make the gap clear.",
            "表を強く、裏を弱く。差をはっきりつける",
        ),
        "accent_upbeats" => t(
            "Accent the &s without leaning on the beat.",
            "裏を強く。表につられて強くならないように",
        ),
        "accent_sixteenth_1" => t(
            "Accent the start of each beat.",
            "拍の頭を強く。手で拍の位置を感じる",
        ),
        "accent_sixteenth_2" => t(
            "Accent the \"e\", always with the left hand.",
            "2 つ目を強く。いつも左手のアクセント",
        ),
        "accent_sixteenth_3" => t(
            "Accent the \"&\". The offbeat 8ths pop out.",
            "3 つ目を強く。8 分の裏が浮き出る",
        ),
        "accent_sixteenth_4" => t(
            "Accent the \"a\" without rushing the next beat.",
            "4 つ目を強く。次の拍につられない",
        ),
        "accent_moving" => t(
            "The accent moves one 16th later each bar.",
            "小節ごとにアクセントが 1 つずつ後ろへ動く",
        ),
        "accent_triplets" => t(
            "Accent the start of each triplet.",
            "3 連の頭を強く。拍の頭が左右で入れ替わる",
        ),
        "accent_threes" => t(
            "An accent every three notes, cutting across the beat.",
            "3 つおきのアクセントが、拍とずれて回っていく",
        ),
        "accent_doubles" => t(
            "Strong first stroke, soft second.",
            "ダブルの 1 打目を強く、2 打目を弱く",
        ),
        "hats_accent_upbeats" => t(
            "Accent the hi-hat on the &s to lift an 8-beat.",
            "ハイハットの裏を強く。8 ビートに動きが出る",
        ),
        // ビート
        "eight_beat_basic" => t(
            "The most basic 8-beat. Start here.",
            "いちばん基本の 8 ビート。まずはここから",
        ),
        "eight_beat" => t(
            "The everyday 8-beat. Place the kick on 3& exactly.",
            "よく使う 8 ビート。3 拍目の裏のバスドラを正確に",
        ),
        "kick_and_of_2" => t(
            "Kick on 2&. Don't crowd the snare.",
            "2 拍目の裏のバスドラ。スネアの前で詰まらない",
        ),
        "kick_and_of_4" => t(
            "Kick on 4& to push into the next bar.",
            "4 拍目の裏のバスドラ。次の小節へつなぐ",
        ),
        "kick_sixteenth" => t(
            "A 16th-note kick. Keep the feet apart from the hands.",
            "16 分の位置のバスドラ。手につられない",
        ),
        "quarter_hats" => t(
            "Quarter-note hi-hat for laid-back songs.",
            "ハイハットを 4 分で。ゆったりした曲の刻み",
        ),
        "sixteen_beat" => t(
            "16-beat with both hands on the hi-hat.",
            "両手でハイハットを 16 分で刻む",
        ),
        "sixteen_beat_kick" => t(
            "16-beat with a busy kick. Hands and feet work apart.",
            "バスドラが多い 16 ビート。手と足を別々に動かす",
        ),
        "sixteen_one_hand" => t(
            "16ths with one hand. Let the accents show the beat.",
            "片手で 16 分を刻む。アクセントで拍を出す",
        ),
        "half_time" => t(
            "Snare on 3 only. A big, slow feel.",
            "スネアは 3 拍目だけ。ゆったり大きく感じる",
        ),
        "two_beat" => t(
            "Kick and snare trading every beat at a fast tempo.",
            "速いテンポでバスドラとスネアを交互に",
        ),
        "snare_every_beat" => t(
            "Snare on every beat, like a fast chorus.",
            "毎拍スネア。速い曲のサビで使う",
        ),
        "four_on_the_floor" => t(
            "Kick on every beat. The base of dance music.",
            "毎拍バスドラ。ダンス系の曲の基本",
        ),
        "shuffle" => t(
            "Swing the hi-hat in triplets.",
            "3 連のハネで刻むシャッフル",
        ),
        "hand_foot_triplet" => t(
            "Two hands and a kick in triplets. Works as a fill too.",
            "手 2 つと足 1 つの 3 連。フィルにも使える",
        ),
        // ジャンル
        "funk_ghost" => t(
            "Funk with soft snare ghost notes.",
            "スネアの小さな音（ゴースト）を混ぜる",
        ),
        "linear" => t(
            "No two notes at once. Get the order exactly right.",
            "どの音も重ならない。手足の順番を正確に",
        ),
        "disco" => t(
            "Four on the floor with open hi-hats on the &s.",
            "4 つ打ちに、裏のオープンハイハット",
        ),
        "hip_hop" => t(
            "A laid-back beat with a heavy kick.",
            "重めのバスドラで、後ろに乗るビート",
        ),
        "half_time_shuffle" => t(
            "Half-time shuffle with ghost notes.",
            "ハネとゴーストを混ぜるハーフタイム",
        ),
        "twelve_eight" => t(
            "Three hi-hats per beat for a slow ballad.",
            "1 拍を 3 つで刻むゆっくりのバラード",
        ),
        "one_drop" => t(
            "Kick and snare only on 3. The reggae basic.",
            "3 拍目にだけバスドラとスネア。レゲエの基本",
        ),
        "bossa_nova" => t(
            "The two-bar bossa nova pattern.",
            "2 小節で一回りするボサノバのリズム",
        ),
        "samba" => t("Samba with a busy kick.", "バスドラが細かく動くサンバ"),
        "jazz_ride" => t(
            "Ride pattern with the hi-hat foot on 2 and 4.",
            "ライドの刻みに、2・4 拍目のハイハットペダル",
        ),
        "jazz_comping" => t(
            "Jazz ride with snare comping on top.",
            "ジャズのライドに、スネアの合いの手を入れる",
        ),
        "drum_and_bass" => t(
            "Fast breakbeat drum and bass.",
            "速いテンポのブレイクビーツ",
        ),
        "blast_beat" => t(
            "Cymbal, snare and kick, fast and relentless.",
            "シンバル・スネア・バスドラを速く刻み続ける",
        ),
        // タム回しとフィル
        "toms_eighths" => t(
            "8ths from the snare down to the floor tom.",
            "スネアからフロアタムへ、8 分で回る",
        ),
        "toms_sixteenths" => t(
            "16ths from high to low. Stay even while moving.",
            "16 分で上から下へ。移っても粒をそろえる",
        ),
        "toms_upward" => t(
            "From the floor tom up to the snare.",
            "フロアタムからスネアへ、下から上に回る",
        ),
        "toms_triplets" => t(
            "Triplets around the toms. The moves don't line up with the beat.",
            "3 連で回る。タムを移る所と拍の頭がずれる",
        ),
        "toms_sextuplets" => t("Fast sextuplets around the toms.", "6 連で速く回る"),
        "snare_and_toms" => t(
            "Right hand on the snare, left hand moving across the toms.",
            "右手はスネア、左手でタムを行き来する",
        ),
        "rll_fill" => t(
            "RLL triplets across toms and snare. A go-to fill.",
            "RLL の 3 連でタムとスネアを回る。定番のフィル",
        ),
        "hand_hand_foot" => t(
            "Hand-hand-kick triplets. A powerful fill.",
            "手・手・足の 3 連。迫力のあるフィル",
        ),
        "fill_one_beat" => t(
            "A 1-beat fill out of the groove and back in.",
            "ビートから 1 拍のフィルを入れて、頭に戻る",
        ),
        "fill_two_beats" => t(
            "A 2-beat fill. Land the return cleanly.",
            "2 拍のフィル。ビートに戻る頭をそろえる",
        ),
        "fill_four_bars" => t(
            "Three bars of groove, one bar of fill, like a song.",
            "3 小節ビートを叩いて 1 小節フィル。曲と同じ流れ",
        ),
        // 足
        "kick_eighths" => t(
            "8th-note kicks. Keep them even.",
            "バスドラを 8 分で。踏む強さと間隔をそろえる",
        ),
        "kick_upbeats" => t(
            "Kicks on the &s, between the hi-hats.",
            "裏拍のバスドラ。ハイハットの間に入れる",
        ),
        "kick_doubles" => t(
            "Two quick kicks. Make the second one clear.",
            "速い 2 連のバスドラ。2 つ目をはっきり",
        ),
        "hihat_foot" => t(
            "Hi-hat foot on every beat while the hands play.",
            "手を叩きながら、ハイハットペダルを毎拍踏む",
        ),
        "hihat_foot_2_4" => t(
            "Hi-hat foot on 2 and 4 under the kick.",
            "バスドラに合わせて、ハイハットペダルを 2・4 拍目で",
        ),
        "kick_and_hihat_foot" => t(
            "Kick and hi-hat foot taking turns.",
            "バスドラとハイハットペダルを交互に",
        ),
        "double_bass_eighths" => t(
            "Double bass basics with a twin pedal. Alternate your feet.",
            "ツインペダルで左右の足を交互に。ツーバスの入門",
        ),
        "double_bass_triplets" => t(
            "Double bass triplets. Keep the feet even.",
            "ツーバスの 3 連。左右の足をそろえる",
        ),
        "double_bass_sixteenths" => t(
            "Double bass 16ths. A metal staple.",
            "ツーバスの 16 分。メタルの基本",
        ),
        "gallop" => t(
            "The galloping kick heard all over metal.",
            "駆けるようなバスドラ。メタルでよく出る",
        ),
        // シンバルとハイハット
        "open_hihat_four" => t(
            "Open the hi-hat on 4& to close out the bar.",
            "4 拍目の裏で開いて、小節を締める",
        ),
        "open_hihat_upbeats" => t(
            "Open on the &s, close on the beat.",
            "裏で開いて、表で閉じる",
        ),
        "ride_and_crash" => t(
            "Crash on 1, then keep time on the ride.",
            "頭でクラッシュ、そのあとはライドで刻む",
        ),
        "hats_to_ride" => t(
            "Switch between hi-hat and ride every bar.",
            "1 小節ずつハイハットとライドを持ち替える",
        ),
        "left_right_crash" => t(
            "Hit the left and right crashes in turn.",
            "左右のクラッシュを打ち分ける",
        ),
        "crash_every_beat" => t(
            "Crash on every beat, like a big chorus.",
            "毎拍クラッシュ。サビの盛り上がりで使う",
        ),
        "kicks_and_crashes" => t(
            "Crash and kick hits, locked together.",
            "クラッシュとバスドラをそろえて決める",
        ),
        // 拍子とポリリズム
        "waltz" => t(
            "The basic 3/4. Make beat 1 clear.",
            "3 拍子の基本。1 拍目をはっきり",
        ),
        "three_four" => t(
            "A 3/4 groove. Don't drift back into four.",
            "3 拍子のビート。4 拍子に戻らない",
        ),
        "six_eight" => t(
            "A 6/8 groove, felt in two.",
            "6/8 のビート。大きく 2 つで感じる",
        ),
        "five_four" => t(
            "Five beats a bar. Count it as 3 + 2.",
            "5 拍子。3＋2 で数えると迷わない",
        ),
        "seven_eight" => t(
            "7/8 as 2 + 2 + 3. Don't rush the last three.",
            "7/8 を 2＋2＋3 で。最後の 3 で慌てない",
        ),
        "three_against_two" => t(
            "Right hand plays 3 while the left plays 2.",
            "右手は 2 拍に 3 つ、左手は 2 つ",
        ),
        "four_against_three" => t(
            "Right hand plays 4 while the left plays 3.",
            "同じ長さに、右手は 4 つ、左手は 3 つ",
        ),
        "triplets_over_kick" => t(
            "Triplets in the hands over quarter-note kicks.",
            "4 分のバスドラの上で、手は 3 連",
        ),
        "dotted_quarter_kick" => t(
            "Dotted-quarter kicks cycling over three bars.",
            "付点 4 分のバスドラが、3 小節で一回りする",
        ),
        // 体内時計
        "gap_1" => t(
            "Hold the tempo while the click is gone.",
            "クリックが消えても、同じテンポのまま",
        ),
        "gap_2" => t(
            "Keep going through the silence and land with the click.",
            "消えている間もそのまま。戻ったクリックと合うか",
        ),
        "gap_4" => t(
            "Four bars on your own. Don't speed up.",
            "自分だけで 4 小節。走らないように",
        ),
        "gap_long" => t(
            "Two bars of click, then six on your own.",
            "クリックは 2 小節だけ。あとの 6 小節は自分で",
        ),
        "groove_gap" => t(
            "Keep an 8-beat steady while the click drops out.",
            "クリックが消えても、8 ビートを同じテンポで",
        ),
        "click_two_four" => t(
            "Hear the click as the backbeat on 2 and 4.",
            "クリックを 2・4 拍目のスネアの位置で聞く",
        ),
        "click_one" => t(
            "Click on 1 only. Fill in the rest yourself.",
            "クリックは小節の頭だけ。あとは自分で数える",
        ),
        "click_upbeats" => t(
            "The click is on the &s. Don't mistake it for the beat.",
            "クリックが裏で鳴る。表と取り違えない",
        ),
        _ => "",
    }
}

/// 難しさの星（★★☆）
pub fn level_stars(level: u8) -> String {
    (1..=3u8)
        .map(|i| if i <= level { '★' } else { '☆' })
        .collect()
}

/// 難しさの名前（やさしい・ふつう・むずかしい）
pub fn level_name(level: u8) -> &'static str {
    match level {
        1 => t("Easy", "やさしい"),
        2 => t("Normal", "ふつう"),
        _ => t("Hard", "むずかしい"),
    }
}

/// やり方のひとこと（基礎練習の画面のやり方の札の下）。どう進むかと、何が記録に残るかを 1 行で
pub fn way_about(w: Way) -> &'static str {
    match w {
        Way::Climb => t(
            "Speeds up a little each step. Your best clean tempo is saved.",
            "段ごとに少しずつ速く。ミスなしで叩けたテンポが記録に残ります",
        ),
        Way::Limit => t(
            "Keeps speeding up until you miss 3 in one step.",
            "どこまで速くできるか。同じ段で 3 回ミスするまで続きます",
        ),
        Way::Endurance(_) => t(
            "One tempo for a few minutes. Stay steady to the end.",
            "同じテンポで数分間。最後までずれずに叩けるか",
        ),
        Way::Blind(_) => t(
            "Learn it in step 1, then play from memory.",
            "1 段目で覚えて、2 段目からは音符を見ずに叩きます",
        ),
        Way::Echo => t(
            "Hear a bar, then play it back.",
            "お手本を 1 小節聞いて、次の 1 小節でまねて叩きます",
        ),
    }
}

/// 分け方の名前
pub fn category_name(c: Category) -> &'static str {
    match c {
        Category::Timing => t("Timing", "タイミング"),
        Category::Rudiments => t("Rudiments", "ルーディメンツ"),
        Category::Accents => t("Accents", "アクセント"),
        Category::Grooves => t("Beats", "ビート"),
        Category::Styles => t("Styles", "ジャンル"),
        Category::Fills => t("Fills and Toms", "タム回しとフィル"),
        Category::Feet => t("Feet", "足"),
        Category::Cymbals => t("Cymbals and Hi-Hat", "シンバルとハイハット"),
        Category::Meters => t("Meters and Polyrhythms", "拍子とポリリズム"),
        Category::InnerClock => t("Inner Clock", "体内時計"),
    }
}

/// やり方の名前（基礎練習の画面の札、結果の見出し）
pub fn way_name(w: Way) -> String {
    match w {
        Way::Climb => t("Speed Up", "テンポを上げる").to_owned(),
        Way::Limit => t("Limit Test", "限界チャレンジ").to_owned(),
        Way::Endurance(m) => tf!("Endurance {m} min", "持久 {m} 分"),
        Way::Blind(Hide::All) => t("Eyes Off", "見ないで").to_owned(),
        Way::Blind(h) => tf!(
            "Eyes Off: {}",
            "見ないで（{}）",
            crate::practice::hide_label(h)
        ),
        Way::Echo => t("Call and Response", "聞いてまねる").to_owned(),
    }
}

/// 手順の名前（右から・左から）
pub fn lead_name(lefty: bool) -> &'static str {
    if lefty {
        t("Left Lead", "左手から")
    } else {
        t("Right Lead", "右手から")
    }
}

/// 手足の名前（結果の行）
pub fn hand_name(h: Hand) -> &'static str {
    match h {
        Hand::Right => t("Right", "右手"),
        Hand::Left => t("Left", "左手"),
        Hand::Foot => t("Right Foot", "右足"),
        Hand::LeftFoot => t("Left Foot", "左足"),
    }
}

/// 手足の文字（音符の横に出す）。足は英語でも日本語でも F でなく、分かりやすい字に
pub fn hand_letter(h: Hand) -> &'static str {
    match h {
        Hand::Right => "R",
        Hand::Left => "L",
        Hand::Foot => t("F", "足"),
        Hand::LeftFoot => t("LF", "左足"),
    }
}

/// 型の説明の行（「16 分音符 · スネア」「3/4 · 8 分音符 · HH・SD・BD」）
pub fn pattern_line(d: &Drill) -> String {
    let lanes = d.lanes();
    let feel = if d.measures() > 1 {
        t("Mixed", "ミックス")
    } else {
        match finest_division(d) {
            Some(1) => t("Quarter Notes", "4 分音符"),
            Some(2) => t("8th Notes", "8 分音符"),
            Some(3) => t("Triplets", "3 連符"),
            Some(4) => t("16th Notes", "16 分音符"),
            Some(5) => t("Quintuplets", "5 連符"),
            Some(6) => t("Sextuplets", "6 連符"),
            _ => t("Mixed", "ミックス"),
        }
    };
    let pads = if lanes == [DrumLane::SD] {
        t("Snare", "スネア").to_owned()
    } else {
        lanes
            .iter()
            .map(|l| l.name())
            .collect::<Vec<_>>()
            .join("・")
    };
    if d.meter == (4, 4) {
        format!("{feel} · {pads}")
    } else {
        format!("{}/{} · {feel} · {pads}", d.meter.0, d.meter.1)
    }
}

/// 4 分音符ひとつをいくつに分ければ型の音符がみな乗るか（1・2・3・4・5・6 のうち一番少ないもの）
fn finest_division(d: &Drill) -> Option<u32> {
    let quarters = f64::from(d.meter.0) * 4.0 / f64::from(d.meter.1);
    let notes = d.notes();
    [1u32, 2, 4, 3, 6, 5].into_iter().find(|&k| {
        notes.iter().all(|n| {
            let x = n.pos() * quarters * f64::from(k);
            (x - x.round()).abs() < 1e-6
        })
    })
}

/// 演奏中のドリル（`Play` が持つ）
#[derive(Debug, Clone)]
pub struct DrillPlay {
    pub run: Run,
    /// 小節の頭の時刻（譜面の時刻。小節の数 + 1）
    measure_ms: Vec<f64>,
    /// 判定の音符ごとの手足（判定の音符と同じ並び）
    pub hands: Vec<Option<Hand>>,
    /// 判定の音符ごとの、アクセントの音か（判定の音符と同じ並び）
    pub accents: Vec<bool>,
    /// 最後に叩いた時刻（判定の時刻）。休みを見つけるのに使う
    last_hit_ms: Option<f64>,
    /// 休みを知らせた
    rest_sent: bool,
    /// 段ごとの落とした数（POOR と MISS。限界チャレンジで終わるかを見る）
    misses: Vec<u32>,
    /// 限界チャレンジで終えた段と、その時刻（判定の時刻）
    pub stopped: Option<(usize, f64)>,
    /// 見ないで・聞いてまねるで、隠した音符を続けてミスしたら次の小節から音符を出す
    pub blindfold: Blindfold,
    /// 聞いてまねるのお手本の音符（譜面の時刻と型の音符）。流して見せ、自動で鳴らす（判定しない）
    pub demo: Vec<(f64, PatternNote)>,
    /// 最後に音符を出すと決めた時刻（譜面の時刻。しばらく知らせる）
    pub peeked_at_ms: Option<f64>,
}

/// これだけ叩かなかったら止める（ミリ秒）。1 小節より短いときは 1 小節
const REST_MS: f64 = 4000.0;

impl DrillPlay {
    pub fn new(run: Run, tempo: &TempoMap, notes: &[dtx::DrumNote]) -> Self {
        let measure_ms = (0..=run.measure_count() as usize)
            .map(|m| tempo.measure_start_ms(m))
            .collect();
        let pattern: Vec<_> = notes.iter().map(|n| run.note_at(n.at, n.lane)).collect();
        let hands = pattern.iter().map(|p| p.map(|p| p.hand)).collect();
        let accents = pattern
            .iter()
            .map(|p| p.is_some_and(|p| p.accent))
            .collect();
        let misses = vec![0; run.steps()];
        let mut d = Self {
            run,
            measure_ms,
            hands,
            accents,
            last_hit_ms: None,
            rest_sent: false,
            misses,
            stopped: None,
            blindfold: Blindfold::default(),
            demo: Vec::new(),
            peeked_at_ms: None,
        };
        d.demo = d
            .run
            .demo_notes()
            .into_iter()
            .map(|(m, n)| {
                let (from, to) = (d.measure_start_ms(m), d.measure_start_ms(m + 1));
                (from + n.pos() * (to - from), n)
            })
            .collect();
        d
    }

    /// お手本の音の時刻（譜面の時刻）とレーン。聞いてまねるだけ
    pub fn demo_hits(&self) -> Vec<(f64, DrumLane)> {
        self.demo.iter().map(|&(ms, n)| (ms, n.lane)).collect()
    }

    /// 譜面の小節 `m` を隠すか（見ないでの 2 段目から、聞いてまねるの自分の小節。
    /// 続けてミスして音符を出すと決めた小節は隠さない）
    pub fn bar_hidden(&self, m: u32) -> bool {
        self.run
            .hidden_index(m)
            .is_some_and(|i| !self.blindfold.shown(i))
    }

    /// 譜面の小節 `m` のレーン `lane` の音符を隠すか
    pub fn hides(&self, m: u32, lane: DrumLane) -> bool {
        self.run.hidden_lanes() & (1 << lane as u16) != 0 && self.bar_hidden(m)
    }

    /// 譜面の時刻 `from_ms` から `to_ms` までにある隠した小節の帯（隠すやり方でなければ None）
    pub fn blind_view(&self, from_ms: f64, to_ms: f64) -> Option<crate::game::BlindView> {
        let lanes = self.run.hidden_lanes();
        let (all, label) = match self.run.way {
            _ if lanes == 0 => return None,
            Way::Echo => (true, t("Your Turn", "まねて叩く").to_owned()),
            Way::Blind(h) => (h == Hide::All, crate::practice::hide_tag(h, lanes)),
            _ => return None,
        };
        let last = self.measure_at(to_ms).min(self.run.measure_count());
        let bars = (self.measure_at(from_ms)..=last)
            .filter(|&m| self.bar_hidden(m))
            .map(|m| (self.measure_start_ms(m), self.measure_start_ms(m + 1)))
            .collect();
        Some(crate::game::BlindView {
            bars,
            lanes,
            all,
            label,
        })
    }

    /// まだ画面に入っていない最初の隠す小節の番号（[`Run::hidden_index`]）。`edge_ms` は画面の上の端の
    /// 譜面の時刻。その時刻より後に始まる小節から探す
    fn unseen_index(&self, edge_ms: f64) -> u32 {
        let end = self.run.measure_count();
        (self.measure_at(edge_ms) + 1..end)
            .find_map(|m| self.run.hidden_index(m))
            .unwrap_or(end)
    }

    /// 音符を判定した（自動で叩いた音符は呼ばない）。`edge_ms` は画面の上の端の譜面の時刻
    /// （隠した音符を続けてミスしたら、そこより先の小節から音符を出す）。
    /// 限界チャレンジで同じ段に 3 つ落としたら、そのときだけ true（そこで終える）
    pub fn on_judged(
        &mut self,
        (measure, lane): (u32, DrumLane),
        judgement: Judgement,
        ms: f64,
        edge_ms: f64,
    ) -> bool {
        let missed = matches!(judgement, Judgement::Poor | Judgement::Miss);
        if missed
            && self.hides(measure, lane)
            && let Some(i) = self.run.hidden_index(measure)
        {
            let unseen = self.unseen_index(edge_ms);
            if self.blindfold.miss(i, unseen) {
                self.peeked_at_ms = Some(ms);
                log::info!("drill: missed hidden bars in a row, showing from bar index {unseen}");
            }
        }
        if self.run.way != Way::Limit
            || self.stopped.is_some()
            || !matches!(judgement, Judgement::Poor | Judgement::Miss)
        {
            return false;
        }
        let Some(s) = self.run.step_of(measure) else {
            return false;
        };
        self.misses[s] += 1;
        if self.misses[s] >= MANY_MISSES {
            self.stopped = Some((s, ms));
            return true;
        }
        false
    }

    /// 段 `step` で落とした数
    pub fn misses_in(&self, step: usize) -> u32 {
        self.misses.get(step).copied().unwrap_or(0)
    }

    /// 譜面の時刻 `ms` の小節（カウントは 0。終わりを過ぎたら最後の次）
    pub fn measure_at(&self, ms: f64) -> u32 {
        let i = self.measure_ms.partition_point(|&s| s <= ms);
        i.saturating_sub(1) as u32
    }

    /// 小節の頭の時刻
    pub fn measure_start_ms(&self, m: u32) -> f64 {
        let last = self.measure_ms.len() - 1;
        self.measure_ms[(m as usize).min(last)]
    }

    /// 譜面の時刻 `ms` でクリックを鳴らすか（最後の小節が終わったら、限界チャレンジで終えたら鳴らさない）
    pub fn clicks_at(&self, ms: f64) -> bool {
        if self.stopped.is_some_and(|(_, at)| ms > at) {
            return false;
        }
        let m = self.measure_at(ms + 0.5);
        m < self.run.measure_count() && self.run.clicks(m)
    }

    /// カウントの小節の何拍目か（1 から。カウントの外は None）
    /// と、その拍の頭の時刻。拍はカウントのクリック（3/4 なら 3 拍、7/8 なら 2+2+3 の 3 つ）
    pub fn count_in_beat(&self, ms: f64) -> Option<(u32, f64)> {
        let (from, to) = (self.measure_ms[0], self.measure_ms[1]);
        if ms < from || ms >= to {
            return None;
        }
        let starts: Vec<f64> = self
            .run
            .clicks_in(0)
            .iter()
            .map(|&(pos, _)| from + pos * (to - from))
            .collect();
        let i = starts.partition_point(|&s| s <= ms).max(1);
        Some((i as u32, starts[i - 1]))
    }

    /// クリックを鳴らす時刻と強さ（譜面の時刻の順）。拍子・クリックの型・消える小節を入れて、終わりの小節まで
    pub fn clicks(&self) -> Vec<(f64, bool)> {
        let mut v = Vec::new();
        for m in 0..self.run.measure_count() {
            let (from, to) = (self.measure_start_ms(m), self.measure_start_ms(m + 1));
            for (pos, accent) in self.run.clicks_in(m) {
                v.push((from + pos * (to - from), accent));
            }
        }
        v
    }

    /// 段 `step` の小節の範囲（譜面の小節）
    pub fn step_measures(&self, step: usize) -> std::ops::Range<u32> {
        self.run.step_range(step)
    }

    /// 叩いた（判定の時刻）
    pub fn on_hit(&mut self, ms: f64) {
        self.last_hit_ms = Some(ms);
        self.rest_sent = false;
    }

    /// 叩くのをやめたか。最初の音符から 1 小節（4 秒より短ければ 4 秒）叩かなければ 1 回だけ true。
    /// 聞いてまねるのお手本の小節は叩かないので、自分の小節の頭から数える
    pub fn check_rest(&mut self, now_ms: f64) -> bool {
        if self.rest_sent || self.stopped.is_some() {
            return false;
        }
        let first = self.measure_ms[1];
        let end = *self.measure_ms.last().unwrap_or(&first);
        if now_ms >= end {
            return false;
        }
        let m = self.measure_at(now_ms).max(1);
        if self.run.is_demo(m) {
            return false;
        }
        let bar = self.measure_start_ms(m + 1) - self.measure_start_ms(m);
        let mut since = self.last_hit_ms.unwrap_or(first).max(first);
        if self.run.is_demo(m - 1) {
            since = since.max(self.measure_start_ms(m));
        }
        if now_ms - since >= bar.max(REST_MS) {
            self.rest_sent = true;
            return true;
        }
        false
    }

    /// 止めたあと、もう一度数え始める（つづけたとき）
    pub fn resume_at(&mut self, ms: f64) {
        self.last_hit_ms = Some(ms);
        self.rest_sent = false;
    }
}

/// ドリルの記録の引き方（ドリルの id と、手順を左からにしたか）。右からと左からは別に数える
pub type RecordKey = (&'static str, bool);

/// ドリルごとのこれまでの記録
pub type DrillRecords = std::collections::HashMap<RecordKey, DrillRecord>;

/// 線に出す、これまでの回の数
pub const TRAIL_RUNS: usize = 8;

/// ドリル 1 つのこれまでの記録（基礎練習の画面に出す）
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DrillRecord {
    /// ミスなしで叩けた一番速いテンポ
    pub best: Option<u32>,
    /// 叩いた回数
    pub runs: u32,
    /// 最後に叩いた時刻（UNIX 秒）
    pub last_at: Option<i64>,
    /// 最近の回の、ミスなしで叩けた一番速いテンポ（古い順、ミスなしの段が無かった回は入れない）
    pub trail: Vec<u32>,
}

impl DrillRecord {
    /// 1 回を足す（古い順に）
    pub fn add(&mut self, started_at: i64, best: Option<u32>) {
        self.runs += 1;
        self.last_at = Some(self.last_at.map_or(started_at, |t| t.max(started_at)));
        if let Some(b) = best {
            self.best = Some(self.best.map_or(b, |x| x.max(b)));
            self.trail.push(b);
            if self.trail.len() > TRAIL_RUNS {
                self.trail.remove(0);
            }
        }
    }
}

/// ドリル 1 回の成績（結果の画面へ）
#[derive(Debug, Clone)]
pub struct DrillOutcome {
    pub run: Run,
    pub summary: Summary,
    /// 叩いた時間（カウントの頭から、やめるまで。ミリ秒）
    pub elapsed_ms: f64,
    /// 今回より前の、ミスなしで叩けた一番速いテンポ（記録を読んでから入れる）
    pub best_before: Option<u32>,
}

impl DrillOutcome {
    /// 今回の最高（ミスなしで叩けた一番速いテンポ）
    pub fn best_now(&self) -> Option<u32> {
        self.summary.best_clean_bpm()
    }

    /// 最高を更新した（前が無ければ、ミスなしの段があれば更新）
    pub fn new_best(&self) -> bool {
        match (self.best_now(), self.best_before) {
            (Some(now), Some(before)) => now > before,
            (Some(_), None) => true,
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::drill::Way;
    use engine::practice_way::Part;

    fn play(id: &str, target: u32, rise: u32) -> DrillPlay {
        let run = Run::new(Drill::find(id).unwrap(), target, rise);
        let chart = dtx::parse(&run.to_dtx(id));
        let tempo = TempoMap::build(&chart);
        let notes = tempo.drum_notes(&chart);
        DrillPlay::new(run, &tempo, &notes)
    }

    #[test]
    fn paths_round_trip() {
        let d = Drill::find("paradiddle").unwrap();
        assert_eq!(of_path(&chart_path(d)), Some(d));
        assert_eq!(of_path(std::path::Path::new("/songs/a/b.dtx")), None);
    }

    #[test]
    fn every_drill_has_a_name_in_both_languages() {
        for d in engine::drill::DRILLS {
            let en = {
                let _en = i18n::scoped(i18n::Lang::En);
                name(d)
            };
            let ja = {
                let _ja = i18n::scoped(i18n::Lang::Ja);
                name(d)
            };
            assert_ne!(en, d.id, "{}", d.id);
            assert_ne!(en, ja, "{}", d.id);
        }
    }

    #[test]
    fn every_drill_says_what_it_is_for_in_one_short_line() {
        for d in engine::drill::DRILLS {
            let en = {
                let _en = i18n::scoped(i18n::Lang::En);
                about(d)
            };
            let ja = {
                let _ja = i18n::scoped(i18n::Lang::Ja);
                about(d)
            };
            assert!(!en.is_empty() && !ja.is_empty(), "{}", d.id);
            assert_ne!(en, ja, "{}", d.id);
            // 右のパネルに 1 行で収まる長さ
            assert!(ja.chars().count() <= 30, "{}: {ja}", d.id);
            assert!(en.chars().count() <= 66, "{}: {en}", d.id);
        }
        assert_eq!(level_stars(1), "★☆☆");
        assert_eq!(level_stars(3), "★★★");
    }

    #[test]
    fn pattern_lines_describe_the_feel_and_pads() {
        let _ja = i18n::scoped(i18n::Lang::Ja);
        let line = |id| pattern_line(Drill::find(id).unwrap());
        assert_eq!(line("paradiddle"), "16 分音符 · スネア");
        assert_eq!(line("double_paradiddle"), "3 連符 · スネア");
        assert_eq!(line("eight_beat"), "8 分音符 · HH・SD・BD");
        assert_eq!(line("quarter"), "4 分音符 · スネア");
        assert_eq!(line("waltz"), "3/4 · 8 分音符 · HH・SD・BD");
        assert_eq!(line("sextuplet"), "6 連符 · スネア");
        assert_eq!(line("three_against_two"), "3 連符 · HH・SD");
    }

    #[test]
    fn clicks_stop_in_the_gap_bars_and_count_in_is_beats() {
        let p = play("gap_2", 120, 0);
        // 120 BPM で 1 小節 2 秒。カウント、鳴る 2 小節、消える 2 小節
        assert!(p.clicks_at(0.0));
        assert!(p.clicks_at(2000.0));
        assert!(p.clicks_at(5999.0));
        assert!(!p.clicks_at(6000.0));
        assert!(!p.clicks_at(9500.0));
        assert!(p.clicks_at(10000.0));
        // 16 小節を叩き終えたら鳴らさない（60 BPM で 1 小節 4 秒、カウントの 1 小節 + 16 小節 = 68 秒）
        let e = play("eighth", 60, 0);
        assert!(e.clicks_at(67_000.0));
        assert!(!e.clicks_at(68_000.0));
        assert_eq!(p.count_in_beat(0.0), Some((1, 0.0)));
        assert_eq!(p.count_in_beat(1600.0), Some((4, 1500.0)));
        assert_eq!(p.count_in_beat(2000.0), None);
        assert_eq!(p.measure_at(2000.0), 1);
        assert_eq!(p.step_measures(1), 5..9);
    }

    #[test]
    fn call_and_response_shows_the_heard_bar_and_hides_your_bar() {
        let run = Run::with(Drill::find("eighth").unwrap(), Way::Echo, 120, 10, false);
        let chart = dtx::parse(&run.to_dtx("echo"));
        let tempo = TempoMap::build(&chart);
        let notes = tempo.drum_notes(&chart);
        let mut p = DrillPlay::new(run, &tempo, &notes);
        // 120 BPM で 1 小節 2 秒。小節 1 はお手本（隠さない）、小節 2 が自分（隠す）
        assert!(!p.hides(1, DrumLane::SD));
        assert!(p.hides(2, DrumLane::SD) && p.hides(4, DrumLane::SD));
        // お手本の音は小節 1 と 3 に 8 つずつ。流して見せるので手順も持つ
        let heard = p.demo_hits();
        assert_eq!(heard.len(), 8 * 8);
        assert_eq!(heard[0], (2000.0, DrumLane::SD));
        assert_eq!(heard[8].0, 6000.0);
        assert_eq!(p.demo[1].1.hand, Hand::Left);
        // 自分の小節を 2 つ続けてミスしたら、画面に入っていない次の自分の小節から 2 つ出す
        // （小節 4 のミスを判定したとき、画面の上の端が 13 秒なら小節 6 はもう見えている）
        let sd = (2, DrumLane::SD);
        assert!(!p.on_judged(sd, Judgement::Miss, 4000.0, 6000.0));
        assert!(!p.on_judged((4, DrumLane::SD), Judgement::Miss, 8000.0, 13_000.0));
        assert!(p.hides(6, DrumLane::SD));
        assert!(!p.hides(8, DrumLane::SD) && !p.hides(10, DrumLane::SD));
        assert!(p.hides(12, DrumLane::SD));
        assert_eq!(p.blindfold.peeks(), 1);
    }

    #[test]
    fn eyes_off_hides_from_the_second_step_and_shows_again_after_two_missed_bars() {
        let run = Run::with(
            Drill::find("eight_beat").unwrap(),
            Way::Blind(Hide::Part(Part::Feet)),
            120,
            10,
            false,
        );
        let chart = dtx::parse(&run.to_dtx("blind"));
        let tempo = TempoMap::build(&chart);
        let notes = tempo.drum_notes(&chart);
        let mut p = DrillPlay::new(run, &tempo, &notes);
        // 1 段目（小節 1〜4）は見せ、小節 5 からバスドラムだけ隠す
        assert!(!p.hides(4, DrumLane::BD));
        assert!(p.hides(5, DrumLane::BD) && !p.hides(5, DrumLane::HH));
        // ミスは隠した音符だけ数える
        assert!(!p.on_judged((5, DrumLane::HH), Judgement::Miss, 10_000.0, 13_000.0));
        assert!(!p.on_judged((6, DrumLane::HH), Judgement::Miss, 12_000.0, 15_000.0));
        assert_eq!(p.blindfold.peeks(), 0);
        // 小節 5・6 のバスドラムを続けてミス。12.5 秒に判定したとき画面の上の端は 15.5 秒で、
        // 小節 7（14〜16 秒）はもう見えているので、小節 8・9 から出す
        p.on_judged((5, DrumLane::BD), Judgement::Poor, 10_500.0, 13_500.0);
        p.on_judged((6, DrumLane::BD), Judgement::Miss, 12_500.0, 15_500.0);
        assert!(p.hides(7, DrumLane::BD));
        assert!(!p.hides(8, DrumLane::BD) && !p.hides(9, DrumLane::BD));
        assert!(p.hides(10, DrumLane::BD));
    }

    #[test]
    fn records_keep_the_best_and_a_short_trail() {
        let mut r = DrillRecord::default();
        for (i, b) in [Some(70), None, Some(80), Some(75)].into_iter().enumerate() {
            r.add(100 + i as i64, b);
        }
        assert_eq!(r.best, Some(80));
        assert_eq!(r.runs, 4);
        assert_eq!(r.last_at, Some(103));
        assert_eq!(r.trail, vec![70, 80, 75]);
        for i in 0..10 {
            r.add(200 + i, Some(90 + i as u32));
        }
        assert_eq!(r.trail.len(), TRAIL_RUNS);
        assert_eq!(r.trail.last(), Some(&99));
    }

    #[test]
    fn hands_follow_the_judge_notes() {
        let p = play("paradiddle", 100, 10);
        let s: String = p.hands[..8].iter().map(|h| h.unwrap().letter()).collect();
        assert_eq!(s, "RLRRLRLL");
        let a: String = p.accents[..8]
            .iter()
            .map(|&a| if a { '>' } else { '-' })
            .collect();
        assert_eq!(a, ">--->---");
        assert!(play("single_stroke", 100, 10).accents.iter().all(|a| !a));
    }

    #[test]
    fn stopping_for_a_bar_is_a_rest_once() {
        let mut p = play("eighth", 60, 0);
        // 60 BPM で 1 小節 4 秒。最初の音符は 4000ms
        assert!(!p.check_rest(7000.0));
        assert!(p.check_rest(8000.0));
        assert!(!p.check_rest(9000.0));
        p.resume_at(9000.0);
        p.on_hit(9100.0);
        assert!(!p.check_rest(12000.0));
        assert!(p.check_rest(13200.0));
    }
}
