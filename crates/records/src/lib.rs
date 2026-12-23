//! 記録。普通のプレイと練習の、音符 1 つごとの結果を SQLite の 1 ファイルに残し、苦手の分析に渡す。
//!
//! - 普通のプレイは「1 周だけの練習」と同じ形で残す（セッション → 周 → 音符）
//! - 音符は「小節・小節の中の位置・レーン」で見分ける。譜面の一部を直しても、ほかの音符の記録はつながる
//! - 表の形は `PRAGMA user_version` の番号で管理し、開くときに足りない分だけ書き換える

use std::path::Path;

use dtx::{DrumLane, NotePos};
use engine::analysis::{NoteResult, TimedHit};
use engine::input::Articulation;
use engine::judge::{Judgement, Tally};
use engine::practice_way::Way;
use rusqlite::{Connection, OpenFlags, OptionalExtension, Transaction, params};

mod progress;

pub use progress::{ChartProgress, PlayTime, ProgressPlay, UntimedLap, UntimedSession, time_kind};
pub use rusqlite::Error;

pub type Result<T> = std::result::Result<T, Error>;

/// 表の形の番号と、その番号にするための SQL（順に当てる）
const MIGRATIONS: &[&str] = &[
    // 1: 譜面・セッション・周・音符・空打ち
    "
    CREATE TABLE charts (
        id INTEGER PRIMARY KEY,
        path TEXT NOT NULL UNIQUE,
        title TEXT NOT NULL,
        artist TEXT NOT NULL,
        -- ファイルの中身のハッシュ（16 進）。エディタで直すと変わる
        hash TEXT NOT NULL,
        -- ハッシュが最後に変わった時刻（UNIX 秒）
        hash_changed_at INTEGER NOT NULL
    );
    CREATE TABLE sessions (
        id INTEGER PRIMARY KEY,
        chart_id INTEGER NOT NULL REFERENCES charts(id),
        -- 'play'（普通のプレイ）か 'practice'（練習）。あとから 'imported'（NX から）と 'drill'（基礎練習）も
        kind TEXT NOT NULL,
        started_at INTEGER NOT NULL,
        -- 遊んだときの譜面のハッシュ
        chart_hash TEXT NOT NULL,
        -- 遊んだときの設定（JSON）
        settings TEXT NOT NULL
    );
    CREATE INDEX sessions_by_chart ON sessions(chart_id, started_at);
    CREATE TABLE laps (
        id INTEGER PRIMARY KEY,
        session_id INTEGER NOT NULL REFERENCES sessions(id),
        lap INTEGER NOT NULL,
        speed REAL NOT NULL,
        -- 最後まで遊んだか
        completed INTEGER NOT NULL,
        -- 練習の合格（普通のプレイは NULL）
        passed INTEGER,
        perfect INTEGER NOT NULL,
        great INTEGER NOT NULL,
        good INTEGER NOT NULL,
        poor INTEGER NOT NULL,
        miss INTEGER NOT NULL,
        stray INTEGER NOT NULL,
        max_combo INTEGER NOT NULL,
        offset_mean_ms REAL,
        offset_sd_ms REAL
    );
    CREATE INDEX laps_by_session ON laps(session_id);
    CREATE TABLE hits (
        lap_id INTEGER NOT NULL REFERENCES laps(id),
        measure INTEGER NOT NULL,
        pos_num INTEGER NOT NULL,
        pos_den INTEGER NOT NULL,
        lane TEXT NOT NULL,
        judgement TEXT NOT NULL,
        -- 叩いた時刻 − 音符の時刻（実時間のミリ秒、マイナスは早い）。見逃しは NULL
        offset_ms REAL,
        velocity INTEGER,
        articulation TEXT,
        hh_pedal INTEGER
    );
    CREATE INDEX hits_by_lap ON hits(lap_id);
    CREATE TABLE strays (
        lap_id INTEGER NOT NULL REFERENCES laps(id),
        -- 曲の時刻（ミリ秒）
        at_ms REAL NOT NULL,
        lane TEXT NOT NULL,
        velocity INTEGER NOT NULL,
        articulation TEXT,
        hh_pedal INTEGER
    );
    CREATE INDEX strays_by_lap ON strays(lap_id);
    ",
    // 2: 音符の拍の中の位置（叩き方のくせに使う）と、練習でクリアした区間（克服の印に使う）
    "
    -- 拍の中の位置（0 以上 1 未満、拍の頭が 0）。前の版の記録は NULL
    ALTER TABLE hits ADD COLUMN beat_pos REAL;
    CREATE TABLE clears (
        id INTEGER PRIMARY KEY,
        chart_id INTEGER NOT NULL REFERENCES charts(id),
        session_id INTEGER NOT NULL REFERENCES sessions(id),
        first_measure INTEGER NOT NULL,
        last_measure INTEGER NOT NULL,
        -- 続けて合格した速度（1.0 以上）
        speed REAL NOT NULL,
        -- クリアした練習を始めた時刻（UNIX 秒）
        cleared_at INTEGER NOT NULL,
        -- 普通のプレイで克服した時刻と、そのときの区間の苦手度（練習の前と後）。まだなら NULL
        overcome_at INTEGER,
        weakness_before REAL,
        weakness_after REAL
    );
    CREATE INDEX clears_by_chart ON clears(chart_id);
    ",
    // 3: 普通のプレイのスコアと達成率と進み具合のバー（結果の画面の New Record と前回のベストに使う）
    "
    CREATE TABLE play_scores (
        session_id INTEGER PRIMARY KEY REFERENCES sessions(id),
        -- XG のスコア（0〜100 万）
        score INTEGER NOT NULL,
        -- 達成率（上流の演奏型スキル、0〜100）
        rate REAL NOT NULL,
        -- 進み具合のバー。64 区間を最初から 1 文字ずつ（上流の score.ini と同じ。
        -- '0' はたどり着いていない、'1' は取りこぼしあり、'2' は全部叩けた、'3' は音符なし）
        progress TEXT NOT NULL,
        -- 最後まで遊んだ（STAGE FAILED や途中でやめたら 0）
        cleared INTEGER NOT NULL
    );
    ",
    // 4: 引き継いだ NX の score.ini（同じファイルを 2 度読まない）
    "
    CREATE TABLE imported_files (
        path TEXT PRIMARY KEY,
        -- 引き継いだ時刻（UNIX 秒）
        imported_at INTEGER NOT NULL
    );
    ",
    // 5: この曲の補正（入力の補正（全体）に足す）。同じ曲の譜面すべてに同じ値を書く
    "
    CREATE TABLE song_offsets (
        -- 譜面のパス
        path TEXT PRIMARY KEY,
        -- 補正（ミリ秒、プラスは遅く叩いても合う向き）
        offset_ms REAL NOT NULL,
        -- 変えた時刻（UNIX 秒）
        updated_at INTEGER NOT NULL
    );
    ",
    // 6: 遊んだ時間（上達の記録の、日ごとの練習時間に使う）
    "
    CREATE TABLE play_time (
        id INTEGER PRIMARY KEY,
        -- 'play'（曲を遊んだ）・'practice'（区間練習）・'drill'（基礎練習）など
        kind TEXT NOT NULL,
        -- 始めた時刻（UNIX 秒）
        started_at INTEGER NOT NULL,
        -- 叩いていた時間（ミリ秒。一時停止のあいだは入れない）
        played_ms INTEGER NOT NULL,
        -- 一緒に残したセッション（記録に残さない遊びは NULL）
        session_id INTEGER REFERENCES sessions(id)
    );
    CREATE INDEX play_time_by_start ON play_time(started_at);
    CREATE INDEX play_time_by_session ON play_time(session_id);
    ",
    // 7: 曲ごとの音源のキット（曲を始めるときに音源をこのキットに切り替える）。同じ曲の譜面すべてに同じ値を書く
    "
    CREATE TABLE song_kits (
        -- 譜面のパス
        path TEXT NOT NULL,
        -- 音源（'roland-v51' など）
        module TEXT NOT NULL,
        -- キットの番号（V51 なら 1〜200）
        kit INTEGER NOT NULL,
        -- 変えた時刻（UNIX 秒）
        updated_at INTEGER NOT NULL,
        PRIMARY KEY (path, module)
    );
    ",
    // 8: 曲ごとの特殊な音（スプラッシュ・クラップなど）の扱い。読み込みの画面で「この曲だけ」にしたもの
    "
    CREATE TABLE song_sound_kinds (
        -- 譜面のパス
        path TEXT PRIMARY KEY,
        -- 種類ごとの扱い（'splash=lane1,clap=auto' など。読み方はアプリが決める）
        places TEXT NOT NULL,
        -- 変えた時刻（UNIX 秒）
        updated_at INTEGER NOT NULL
    );
    ",
    // 9: 特殊な音の扱いを聞かずに始める曲（読み込みの画面の板で「この曲は次から聞かずに始める」にしたもの）。
    // 同じ曲の譜面すべてに書く。ここに無い曲は、全体の設定が聞くなら曲を始める前に聞く
    "
    CREATE TABLE song_sound_kinds_quiet (
        -- 譜面のパス
        path TEXT PRIMARY KEY,
        -- 変えた時刻（UNIX 秒）
        updated_at INTEGER NOT NULL
    );
    ",
    // 10: 曲ごとのドラムの音のバランス（ミキサーの「この曲」。全曲の値からの差）。同じ曲の譜面すべてに同じ値を書く
    "
    CREATE TABLE song_mix (
        -- 譜面のパス
        path TEXT PRIMARY KEY,
        -- パートごとの差（'hh=-3,rd=2.5' など、dB。読み方はアプリが決める）
        gains TEXT NOT NULL,
        -- 変えた時刻（UNIX 秒）
        updated_at INTEGER NOT NULL
    );
    ",
    // 11: お気に入りの曲。同じ曲の譜面すべてに書く
    "
    CREATE TABLE favorites (
        -- 譜面のパス
        path TEXT PRIMARY KEY,
        -- お気に入りにした時刻（UNIX 秒）
        added_at INTEGER NOT NULL
    );
    ",
];

/// 譜面 1 つの見分け方
#[derive(Debug, Clone, Copy)]
pub struct ChartKey<'a> {
    pub path: &'a str,
    pub title: &'a str,
    pub artist: &'a str,
    /// ファイルの中身のハッシュ（[`hash_bytes`]）
    pub hash: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionKind {
    Play,
    Practice,
    /// NX の score.ini から引き継いだプレイ（スコアと判定の数だけで、音符ごとの結果は無い。苦手の分析には使わない）
    Imported,
    /// 基礎練習（曲を使わないドリル）。譜面のパスは `drill:<id>`、周は段ごと
    Drill,
}

impl SessionKind {
    fn name(self) -> &'static str {
        match self {
            Self::Play => "play",
            Self::Practice => "practice",
            Self::Imported => "imported",
            Self::Drill => "drill",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        [Self::Play, Self::Practice, Self::Imported, Self::Drill]
            .into_iter()
            .find(|k| k.name() == name)
    }
}

/// 基礎練習 1 回（[`Records::drill_sessions`]）
#[derive(Debug, Clone, PartialEq)]
pub struct DrillSession {
    pub chart_path: String,
    pub started_at: i64,
    pub settings: String,
}

/// 等速で叩いた周 1 つぶんの、音符ごとの判定
#[derive(Debug, Clone, PartialEq)]
pub struct RecentLap {
    pub kind: SessionKind,
    pub results: Vec<NoteResult>,
}

/// 音符 1 つの、POOR と MISS になった回数
#[derive(Debug, Clone, PartialEq)]
pub struct NoteMiss {
    pub at: NotePos,
    pub lane: DrumLane,
    pub misses: u32,
}

/// 普通のプレイ 1 回、または練習 1 回
#[derive(Debug, Clone)]
pub struct Session {
    pub kind: SessionKind,
    /// 始めた時刻（UNIX 秒）
    pub started_at: i64,
    /// 遊んだときの設定（JSON）
    pub settings: String,
    pub laps: Vec<Lap>,
    /// 練習で区間をクリアした（等速以上で続けて合格した）
    pub clear: Option<SectionClear>,
    /// 普通のプレイのスコアと達成率（練習は None）
    pub score: Option<PlayScore>,
}

/// 普通のプレイ 1 回のスコアと達成率と進み具合
#[derive(Debug, Clone, PartialEq)]
pub struct PlayScore {
    pub score: i64,
    /// 達成率（0〜100）
    pub rate: f64,
    /// 進み具合のバー（64 文字。[`PlayScore::reached`] を参照）
    pub progress: String,
    /// 最後まで遊んだ
    pub cleared: bool,
}

impl PlayScore {
    /// 進み具合のバーで、たどり着いた区間の数（上流 `tProgressBarLength`）。形が違えば 0
    pub fn reached(progress: &str) -> usize {
        if progress.chars().count() != PROGRESS_SECTIONS {
            return 0;
        }
        progress.chars().filter(|&c| c != '0').count()
    }
}

/// 進み具合のバーの区間の数（上流 `nSectionIntervalCount`）
pub const PROGRESS_SECTIONS: usize = 64;

/// 譜面のこれまでのベスト（結果の画面に出す）
#[derive(Debug, Clone, PartialEq)]
pub struct BestScore {
    /// 最後まで遊んだプレイの一番高い達成率。まだ無ければ None
    pub rate: Option<f64>,
    /// 一番高いスコア
    pub score: Option<i64>,
    /// 前回までのベストの進み具合。達成率が一番高かったプレイのもの、
    /// 最後まで遊んだプレイが無ければ一番先までたどり着いたもの（上流と同じ）
    pub progress: Option<String>,
}

/// 最後まで遊んだ普通のプレイ 1 回（選曲画面のランクとスキルに使う）
#[derive(Debug, Clone, PartialEq)]
pub struct ClearedPlay {
    pub chart_path: String,
    /// 達成率（0〜100）
    pub rate: f64,
    pub tally: Tally,
}

/// セッション 1 つぶんの、叩けた音符のずれ（等速以上の周だけ）
#[derive(Debug, Clone, PartialEq)]
pub struct SessionLag {
    pub chart_path: String,
    /// 始めた時刻（UNIX 秒）
    pub started_at: i64,
    /// 遊んだときの設定（JSON。そのときの補正が入っている）
    pub settings: String,
    /// 叩けた音符の数（PERFECT〜POOR）
    pub hits: u32,
    /// ずれの平均（ミリ秒、マイナスは早い。補正を引いたあとの値）
    pub mean_ms: f64,
}

/// 練習でクリアした区間
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SectionClear {
    pub first: u32,
    pub last: u32,
    /// 続けて合格した速度（1.0 以上）
    pub speed: f64,
}

/// 残っているクリアの記録
#[derive(Debug, Clone, PartialEq)]
pub struct ClearRecord {
    pub first: u32,
    pub last: u32,
    pub speed: f64,
    pub cleared_at: i64,
    /// 克服した時刻と、そのときの区間の苦手度（練習の前、後）
    pub overcome: Option<(i64, Option<f64>, Option<f64>)>,
}

/// 1 周（普通のプレイは 1 周だけ）
#[derive(Debug, Clone)]
pub struct Lap {
    pub speed: f64,
    pub completed: bool,
    pub passed: Option<bool>,
    pub tally: Tally,
    pub offset_mean_ms: Option<f64>,
    pub offset_sd_ms: Option<f64>,
    pub hits: Vec<NoteHit>,
    pub strays: Vec<StrayHit>,
}

/// 音符 1 つの結果
#[derive(Debug, Clone, PartialEq)]
pub struct NoteHit {
    pub at: NotePos,
    pub lane: DrumLane,
    pub judgement: Judgement,
    pub offset_ms: Option<f64>,
    pub velocity: Option<u8>,
    pub articulation: Option<Articulation>,
    pub hh_pedal: Option<u8>,
    /// 拍の中の位置（0 以上 1 未満、拍の頭が 0）
    pub beat_pos: Option<f64>,
}

/// 空打ち 1 つ
#[derive(Debug, Clone, PartialEq)]
pub struct StrayHit {
    pub at_ms: f64,
    pub lane: DrumLane,
    pub velocity: u8,
    pub articulation: Option<Articulation>,
    pub hh_pedal: Option<u8>,
}

/// 普通のプレイか引き継いだ記録 1 回（選曲のランキングの行）
#[derive(Debug, Clone, PartialEq)]
pub struct PlayEntry {
    pub session_id: i64,
    /// 始めた時刻（UNIX 秒）
    pub started_at: i64,
    /// 遊んだときの譜面のハッシュ（[`hash_bytes`]。読めなければ None）
    pub chart_hash: Option<u64>,
    pub tally: Tally,
    /// 最後まで遊んだ
    pub completed: bool,
    /// スコアと達成率（自動で叩くレーンがあったプレイは None）
    pub score: Option<PlayScore>,
}

/// 選曲のランキングの 1 行
#[derive(Debug, Clone, PartialEq)]
pub struct RankEntry {
    pub entry: PlayEntry,
    /// リプレイを見られる（このアプリで遊んだ普通のプレイ）。引き継いだ記録はスコアだけで見られない
    pub replay: bool,
}

/// リプレイに使う、普通のプレイ 1 回の叩いた記録
#[derive(Debug, Clone, PartialEq)]
pub struct PlayTakes {
    pub entry: PlayEntry,
    pub chart_path: String,
    /// 遊んだときの設定（JSON）
    pub settings: String,
    pub hits: Vec<NoteHit>,
    pub strays: Vec<StrayHit>,
}

pub struct Records {
    conn: Connection,
}

/// 記録のファイル `src` を `dest` に写す（バックアップ）。表の形は書き換えずに、読むだけで開く。
/// `VACUUM INTO` なので、書きかけの分（WAL）も含めて形のそろった 1 つのファイルになる。`dest` があれば失敗する
pub fn backup_file(src: &Path, dest: &Path) -> Result<()> {
    let conn = Connection::open_with_flags(
        src,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    let dest = dest
        .to_str()
        .ok_or_else(|| rusqlite::Error::InvalidPath(dest.to_owned()))?;
    conn.execute("VACUUM INTO ?1", [dest])?;
    Ok(())
}

impl Records {
    /// ファイルを開く（無ければ作る）。フォルダは呼ぶ側で作っておく
    pub fn open(path: &Path) -> Result<Self> {
        Self::init(Connection::open(path)?)
    }

    /// メモリの中だけに作る（テスト用）
    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.pragma_update(None, "foreign_keys", true)?;
        let mut r = Self { conn };
        r.migrate()?;
        Ok(r)
    }

    /// 表の形の番号
    pub fn schema_version(&self) -> Result<usize> {
        let v: i64 = self
            .conn
            .pragma_query_value(None, "user_version", |row| row.get(0))?;
        Ok(usize::try_from(v).unwrap_or(0))
    }

    fn migrate(&mut self) -> Result<()> {
        let current = self.schema_version()?;
        for (i, sql) in MIGRATIONS.iter().enumerate().skip(current) {
            let tx = self.conn.transaction()?;
            tx.execute_batch(sql)?;
            tx.pragma_update(None, "user_version", (i + 1) as i64)?;
            tx.commit()?;
        }
        Ok(())
    }

    /// セッションを 1 つ残す。返すのはセッションの番号
    pub fn save(&mut self, chart: &ChartKey, session: &Session) -> Result<i64> {
        let tx = self.conn.transaction()?;
        let session_id = insert_session(&tx, chart, session)?;
        tx.commit()?;
        Ok(session_id)
    }

    /// 譜面のこれまでのベスト。`before`（セッションの番号）があれば、それより前のプレイだけから
    pub fn best_score(&self, chart_path: &str, before: Option<i64>) -> Result<BestScore> {
        let mut q = self.conn.prepare(
            "SELECT p.score, p.rate, p.progress, p.cleared
             FROM play_scores p
             JOIN sessions s ON s.id = p.session_id
             JOIN charts c ON c.id = s.chart_id
             WHERE c.path = ?1 AND (?2 IS NULL OR s.id < ?2)
             ORDER BY s.started_at, s.id",
        )?;
        let rows = q
            .query_map(params![chart_path, before], |row| {
                Ok(PlayScore {
                    score: row.get(0)?,
                    rate: row.get(1)?,
                    progress: row.get(2)?,
                    cleared: row.get(3)?,
                })
            })?
            .collect::<Result<Vec<_>>>()?;
        let score = rows.iter().filter(|p| p.cleared).map(|p| p.score).max();
        // 同じ達成率なら先に出したもの
        let mut best: Option<&PlayScore> = None;
        for p in rows.iter().filter(|p| p.cleared) {
            if best.is_none_or(|b| p.rate > b.rate) {
                best = Some(p);
            }
        }
        let progress = match best {
            Some(b) => Some(b.progress.clone()),
            None => {
                let mut far: Option<&PlayScore> = None;
                for p in &rows {
                    if far.is_none_or(|f| {
                        PlayScore::reached(&p.progress) >= PlayScore::reached(&f.progress)
                    }) {
                        far = Some(p);
                    }
                }
                far.map(|f| f.progress.clone())
            }
        };
        Ok(BestScore {
            rate: best.map(|b| b.rate),
            score,
            progress,
        })
    }

    /// 譜面を最後まで遊んだ普通のプレイの達成率。新しい順に `limit` 件まで。
    /// `before`（セッションの番号）があれば、それより前のプレイだけから
    pub fn cleared_rates(
        &self,
        chart_path: &str,
        before: Option<i64>,
        limit: usize,
    ) -> Result<Vec<f64>> {
        let mut q = self.conn.prepare(
            "SELECT p.rate
             FROM play_scores p
             JOIN sessions s ON s.id = p.session_id
             JOIN charts c ON c.id = s.chart_id
             WHERE c.path = ?1 AND p.cleared AND (?2 IS NULL OR s.id < ?2)
             ORDER BY s.started_at DESC, s.id DESC
             LIMIT ?3",
        )?;
        q.query_map(params![chart_path, before, limit as i64], |row| row.get(0))?
            .collect()
    }

    /// 譜面を、練習の「曲を通して」で速さ `speed`（0.8 なら 80%）にして最後まで叩いたときの、判定の数。新しい順。
    /// 自動で叩くレーンがあったものは入れない。`before`（セッションの番号）があれば、それより前のものだけから
    pub fn through_tallies(
        &self,
        chart_path: &str,
        speed: f64,
        before: Option<i64>,
    ) -> Result<Vec<Tally>> {
        let mut q = self.conn.prepare(
            "SELECT l.perfect, l.great, l.good, l.poor, l.miss, l.max_combo
             FROM laps l
             JOIN sessions s ON s.id = l.session_id
             JOIN charts c ON c.id = s.chart_id
             WHERE c.path = ?1 AND s.kind = 'practice' AND l.completed
                 AND abs(l.speed - ?2) < 1e-6
                 AND instr(s.settings, ?3) > 0 AND instr(s.settings, '\"auto\":[') = 0
                 AND (?4 IS NULL OR s.id < ?4)
             ORDER BY s.started_at DESC, s.id DESC",
        )?;
        let way = format!("\"way\":\"{}\"", Way::Through.key());
        q.query_map(params![chart_path, speed, way, before], |row| {
            Ok(Tally {
                perfect: row.get(0)?,
                great: row.get(1)?,
                good: row.get(2)?,
                poor: row.get(3)?,
                miss: row.get(4)?,
                max_combo: row.get(5)?,
                ..Default::default()
            })
        })?
        .collect()
    }

    /// 最後まで遊んだ普通のプレイ。すべての譜面の
    pub fn cleared_plays(&self) -> Result<Vec<ClearedPlay>> {
        let mut q = self.conn.prepare(
            "SELECT c.path, p.rate, l.perfect, l.great, l.good, l.poor, l.miss, l.max_combo
             FROM play_scores p
             JOIN sessions s ON s.id = p.session_id
             JOIN charts c ON c.id = s.chart_id
             JOIN laps l ON l.session_id = s.id AND l.lap = 0
             WHERE p.cleared",
        )?;
        q.query_map([], |row| {
            Ok(ClearedPlay {
                chart_path: row.get(0)?,
                rate: row.get(1)?,
                tally: Tally {
                    perfect: row.get(2)?,
                    great: row.get(3)?,
                    good: row.get(4)?,
                    poor: row.get(5)?,
                    miss: row.get(6)?,
                    max_combo: row.get(7)?,
                    ..Default::default()
                },
            })
        })?
        .collect()
    }

    /// もう引き継いだファイル（NX の score.ini）
    pub fn imported_files(&self) -> Result<std::collections::HashSet<String>> {
        let mut q = self.conn.prepare("SELECT path FROM imported_files")?;
        q.query_map([], |row| row.get(0))?.collect()
    }

    /// ファイルから引き継いだセッションを残し、そのファイルを引き継ぎ済みにする（まとめて 1 回で）
    pub fn import(
        &mut self,
        file: &str,
        chart: &ChartKey,
        sessions: &[Session],
        at: i64,
    ) -> Result<()> {
        let tx = self.conn.transaction()?;
        for session in sessions {
            insert_session(&tx, chart, session)?;
        }
        tx.execute(
            "INSERT OR REPLACE INTO imported_files (path, imported_at) VALUES (?1, ?2)",
            params![file, at],
        )?;
        tx.commit()
    }

    /// 譜面ごとの最後に遊んだ時刻（UNIX 秒。練習も含む）
    pub fn last_played(&self) -> Result<Vec<(String, i64)>> {
        let mut q = self.conn.prepare(
            "SELECT c.path, MAX(s.started_at)
             FROM sessions s JOIN charts c ON c.id = s.chart_id
             GROUP BY c.id",
        )?;
        q.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect()
    }

    /// 基礎練習のセッション（譜面のパス、始めた時刻、設定の JSON）。古い順
    pub fn drill_sessions(&self) -> Result<Vec<DrillSession>> {
        let mut q = self.conn.prepare(
            "SELECT c.path, s.started_at, s.settings
             FROM sessions s JOIN charts c ON c.id = s.chart_id
             WHERE s.kind = 'drill'
             ORDER BY s.started_at, s.id",
        )?;
        q.query_map([], |row| {
            Ok(DrillSession {
                chart_path: row.get(0)?,
                started_at: row.get(1)?,
                settings: row.get(2)?,
            })
        })?
        .collect()
    }

    /// 譜面のクリアの記録。古い順
    pub fn clears(&self, chart_path: &str) -> Result<Vec<ClearRecord>> {
        let mut q = self.conn.prepare(
            "SELECT k.first_measure, k.last_measure, k.speed, k.cleared_at,
                 k.overcome_at, k.weakness_before, k.weakness_after
             FROM clears k JOIN charts c ON c.id = k.chart_id
             WHERE c.path = ?1
             ORDER BY k.cleared_at, k.id",
        )?;
        q.query_map(params![chart_path], |row| {
            let overcome_at: Option<i64> = row.get(4)?;
            let before: Option<f64> = row.get(5)?;
            let after: Option<f64> = row.get(6)?;
            Ok(ClearRecord {
                first: row.get(0)?,
                last: row.get(1)?,
                speed: row.get(2)?,
                cleared_at: row.get(3)?,
                overcome: overcome_at.map(|at| (at, before, after)),
            })
        })?
        .collect()
    }

    /// まだ克服していない区間（小節 `first`〜`last`）のクリアを、時刻 `at` に克服したことにする。
    /// `before` と `after` は区間の苦手度（練習の前と、克服したプレイのあと）。返すのは書き換えた数
    pub fn mark_overcome(
        &mut self,
        chart_path: &str,
        first: u32,
        last: u32,
        at: i64,
        before: Option<f64>,
        after: Option<f64>,
    ) -> Result<usize> {
        self.conn.execute(
            "UPDATE clears SET overcome_at = ?4, weakness_before = ?5, weakness_after = ?6
             WHERE overcome_at IS NULL AND first_measure = ?2 AND last_measure = ?3
                 AND chart_id = (SELECT id FROM charts WHERE path = ?1)",
            params![chart_path, first, last, at, before, after],
        )
    }

    /// この曲の補正（ミリ秒）。決めていなければ None
    pub fn song_offset(&self, chart_path: &str) -> Result<Option<f64>> {
        let mut q = self
            .conn
            .prepare_cached("SELECT offset_ms FROM song_offsets WHERE path = ?1")?;
        let mut rows = q.query(params![chart_path])?;
        match rows.next()? {
            Some(row) => row.get(0).map(Some),
            None => Ok(None),
        }
    }

    /// この曲の補正を、曲の譜面 `chart_paths` すべてに書く。0 なら消す
    pub fn set_song_offset(&mut self, chart_paths: &[&str], offset_ms: f64, at: i64) -> Result<()> {
        let tx = self.conn.transaction()?;
        for path in chart_paths {
            if offset_ms == 0.0 {
                tx.execute("DELETE FROM song_offsets WHERE path = ?1", params![path])?;
            } else {
                tx.execute(
                    "INSERT INTO song_offsets (path, offset_ms, updated_at) VALUES (?1, ?2, ?3)
                     ON CONFLICT(path) DO UPDATE SET
                         offset_ms = excluded.offset_ms, updated_at = excluded.updated_at",
                    params![path, offset_ms, at],
                )?;
            }
        }
        tx.commit()
    }

    /// この曲で音源 `module` に使うキット。決めていなければ None
    pub fn song_kit(&self, chart_path: &str, module: &str) -> Result<Option<u16>> {
        let mut q = self
            .conn
            .prepare_cached("SELECT kit FROM song_kits WHERE path = ?1 AND module = ?2")?;
        let mut rows = q.query(params![chart_path, module])?;
        match rows.next()? {
            Some(row) => row.get(0).map(Some),
            None => Ok(None),
        }
    }

    /// この曲で音源 `module` に使うキットを、曲の譜面 `chart_paths` すべてに書く。None なら消す
    pub fn set_song_kit(
        &mut self,
        chart_paths: &[&str],
        module: &str,
        kit: Option<u16>,
        at: i64,
    ) -> Result<()> {
        let tx = self.conn.transaction()?;
        for path in chart_paths {
            match kit {
                None => {
                    tx.execute(
                        "DELETE FROM song_kits WHERE path = ?1 AND module = ?2",
                        params![path, module],
                    )?;
                }
                Some(kit) => {
                    tx.execute(
                        "INSERT INTO song_kits (path, module, kit, updated_at) VALUES (?1, ?2, ?3, ?4)
                         ON CONFLICT(path, module) DO UPDATE SET
                             kit = excluded.kit, updated_at = excluded.updated_at",
                        params![path, module, kit, at],
                    )?;
                }
            }
        }
        tx.commit()
    }

    /// この譜面だけの特殊な音の扱い（決めていなければ None）
    pub fn song_sound_kinds(&self, chart_path: &str) -> Result<Option<String>> {
        let mut q = self
            .conn
            .prepare_cached("SELECT places FROM song_sound_kinds WHERE path = ?1")?;
        let mut rows = q.query(params![chart_path])?;
        match rows.next()? {
            Some(row) => row.get(0).map(Some),
            None => Ok(None),
        }
    }

    /// この譜面だけの特殊な音の扱いを残す。None なら消す（全部の曲の設定に戻す）
    pub fn set_song_sound_kinds(
        &mut self,
        chart_path: &str,
        places: Option<&str>,
        at: i64,
    ) -> Result<()> {
        match places {
            None => {
                self.conn.execute(
                    "DELETE FROM song_sound_kinds WHERE path = ?1",
                    params![chart_path],
                )?;
            }
            Some(places) => {
                self.conn.execute(
                    "INSERT INTO song_sound_kinds (path, places, updated_at) VALUES (?1, ?2, ?3)
                     ON CONFLICT(path) DO UPDATE SET
                         places = excluded.places, updated_at = excluded.updated_at",
                    params![chart_path, places, at],
                )?;
            }
        }
        Ok(())
    }

    /// この譜面のドラムの音のバランス（全曲の値からの差。決めていなければ None）
    pub fn song_mix(&self, chart_path: &str) -> Result<Option<String>> {
        let mut q = self
            .conn
            .prepare_cached("SELECT gains FROM song_mix WHERE path = ?1")?;
        let mut rows = q.query(params![chart_path])?;
        match rows.next()? {
            Some(row) => row.get(0).map(Some),
            None => Ok(None),
        }
    }

    /// 曲の譜面 `chart_paths` すべてに、ドラムの音のバランスを残す。None なら消す（全曲の値に戻す）
    pub fn set_song_mix(
        &mut self,
        chart_paths: &[&str],
        gains: Option<&str>,
        at: i64,
    ) -> Result<()> {
        let tx = self.conn.transaction()?;
        for path in chart_paths {
            match gains {
                None => {
                    tx.execute("DELETE FROM song_mix WHERE path = ?1", params![path])?;
                }
                Some(gains) => {
                    tx.execute(
                        "INSERT INTO song_mix (path, gains, updated_at) VALUES (?1, ?2, ?3)
                         ON CONFLICT(path) DO UPDATE SET
                             gains = excluded.gains, updated_at = excluded.updated_at",
                        params![path, gains, at],
                    )?;
                }
            }
        }
        tx.commit()
    }

    /// この譜面を、特殊な音の扱いを聞かずに始める曲にしているか
    pub fn song_sound_kinds_quiet(&self, chart_path: &str) -> Result<bool> {
        let mut q = self
            .conn
            .prepare_cached("SELECT 1 FROM song_sound_kinds_quiet WHERE path = ?1")?;
        q.exists(params![chart_path])
    }

    /// 曲の譜面 `chart_paths` すべてを、特殊な音の扱いを聞かずに始める曲にする（`quiet` が false なら聞く曲に戻す）
    pub fn set_song_sound_kinds_quiet(
        &mut self,
        chart_paths: &[&str],
        quiet: bool,
        at: i64,
    ) -> Result<()> {
        let tx = self.conn.transaction()?;
        for path in chart_paths {
            if quiet {
                tx.execute(
                    "INSERT INTO song_sound_kinds_quiet (path, updated_at) VALUES (?1, ?2)
                     ON CONFLICT(path) DO UPDATE SET updated_at = excluded.updated_at",
                    params![path, at],
                )?;
            } else {
                tx.execute(
                    "DELETE FROM song_sound_kinds_quiet WHERE path = ?1",
                    params![path],
                )?;
            }
        }
        tx.commit()
    }

    /// お気に入りの譜面と、お気に入りにした時刻（UNIX 秒）
    pub fn favorites(&self) -> Result<Vec<(String, i64)>> {
        let mut q = self.conn.prepare("SELECT path, added_at FROM favorites")?;
        q.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect()
    }

    /// 曲の譜面 `chart_paths` すべてをお気に入りにする（`on` が false なら外す）
    pub fn set_favorite(&mut self, chart_paths: &[&str], on: bool, at: i64) -> Result<()> {
        let tx = self.conn.transaction()?;
        for path in chart_paths {
            if on {
                tx.execute(
                    "INSERT INTO favorites (path, added_at) VALUES (?1, ?2)
                     ON CONFLICT(path) DO UPDATE SET added_at = excluded.added_at",
                    params![path, at],
                )?;
            } else {
                tx.execute("DELETE FROM favorites WHERE path = ?1", params![path])?;
            }
        }
        tx.commit()
    }

    /// 直近 `sessions` 回のプレイと練習の、叩けた音符のずれ（新しい順。すべての譜面）。
    /// 等速より遅い周と、ずれの無いセッション（自動演奏だけ、引き継いだ記録）は入れない
    pub fn recent_lags(&self, sessions: usize) -> Result<Vec<SessionLag>> {
        let mut q = self.conn.prepare(
            "SELECT c.path, s.started_at, s.settings,
                 SUM(l.perfect + l.great + l.good + l.poor) AS n,
                 SUM(l.offset_mean_ms * (l.perfect + l.great + l.good + l.poor))
             FROM laps l
             JOIN sessions s ON s.id = l.session_id
             JOIN charts c ON c.id = s.chart_id
             WHERE l.offset_mean_ms IS NOT NULL AND l.speed >= 1.0 - 1e-6
                 AND s.kind IN ('play', 'practice')
             GROUP BY s.id
             HAVING n > 0
             ORDER BY s.started_at DESC, s.id DESC
             LIMIT ?1",
        )?;
        q.query_map(params![sessions as i64], |row| {
            let hits: u32 = row.get(3)?;
            let sum: f64 = row.get(4)?;
            Ok(SessionLag {
                chart_path: row.get(0)?,
                started_at: row.get(1)?,
                settings: row.get(2)?,
                hits,
                mean_ms: sum / f64::from(hits),
            })
        })?
        .collect()
    }

    /// 等速（100%）で叩けた音符のずれと拍の中の位置。すべての譜面の、直近 `sessions` 回のプレイと練習から
    pub fn recent_timed_hits(&self, sessions: usize) -> Result<Vec<TimedHit>> {
        let mut q = self.conn.prepare(
            "SELECT h.lane, h.beat_pos, h.offset_ms
             FROM hits h JOIN laps l ON l.id = h.lap_id
             WHERE h.offset_ms IS NOT NULL AND h.beat_pos IS NOT NULL
                 AND abs(l.speed - 1.0) < 1e-6
                 AND l.session_id IN (SELECT id FROM sessions WHERE kind IN ('play', 'practice')
                     ORDER BY started_at DESC, id DESC LIMIT ?1)",
        )?;
        q.query_map(params![sessions as i64], |row| {
            let lane: String = row.get(0)?;
            Ok((lane, row.get::<_, f64>(1)?, row.get::<_, f64>(2)?))
        })?
        .filter_map(|r| match r {
            Ok((lane, beat_pos, offset_ms)) => DrumLane::from_name(&lane).map(|lane| {
                Ok(TimedHit {
                    lane,
                    beat_pos,
                    offset_ms,
                })
            }),
            Err(e) => Some(Err(e)),
        })
        .collect()
    }

    /// 等速（100%）で叩いた周の、音符ごとの判定。新しい順。
    /// 普通のプレイは直近 `plays` 回、練習は直近 `practice_laps` 周まで（練習の周は区間しか叩かないので多めに読む）。
    /// `before` があれば、その時刻（UNIX 秒）より前に始めたセッションだけ
    pub fn recent_results(
        &self,
        chart_path: &str,
        plays: usize,
        practice_laps: usize,
        before: Option<i64>,
    ) -> Result<Vec<RecentLap>> {
        let ids = self.recent_lap_ids(chart_path, plays, practice_laps, before)?;
        let mut hits = self
            .conn
            .prepare("SELECT measure, judgement FROM hits WHERE lap_id = ?1")?;
        ids.into_iter()
            .map(|(id, kind)| {
                let results = hits
                    .query_map(params![id], |row| {
                        let measure: u32 = row.get(0)?;
                        let name: String = row.get(1)?;
                        Ok((measure, name))
                    })?
                    .filter_map(|r| match r {
                        Ok((measure, name)) => Judgement::from_name(&name)
                            .map(|judgement| Ok(NoteResult { measure, judgement })),
                        Err(e) => Some(Err(e)),
                    })
                    .collect::<Result<Vec<_>>>()?;
                Ok(RecentLap { kind, results })
            })
            .collect()
    }

    /// [`recent_results`](Self::recent_results) と同じ周で、音符ごとに POOR と MISS になった回数。
    /// 譜面の絵でよくミスする音に印を付けるのに使う
    pub fn recent_note_misses(
        &self,
        chart_path: &str,
        plays: usize,
        practice_laps: usize,
        before: Option<i64>,
    ) -> Result<Vec<NoteMiss>> {
        let ids = self.recent_lap_ids(chart_path, plays, practice_laps, before)?;
        let mut hits = self.conn.prepare(
            "SELECT measure, pos_num, pos_den, lane FROM hits
             WHERE lap_id = ?1 AND judgement IN (?2, ?3)",
        )?;
        let mut counts: std::collections::BTreeMap<(NotePos, DrumLane), u32> =
            std::collections::BTreeMap::new();
        for (id, _) in ids {
            let rows = hits.query_map(
                params![id, Judgement::Poor.name(), Judgement::Miss.name()],
                |row| {
                    Ok((
                        row.get::<_, u32>(0)?,
                        row.get::<_, u32>(1)?,
                        row.get::<_, u32>(2)?,
                        row.get::<_, String>(3)?,
                    ))
                },
            )?;
            for r in rows {
                let (measure, num, den, lane) = r?;
                if let Some(lane) = DrumLane::from_name(&lane) {
                    *counts
                        .entry((NotePos::new(measure, num, den), lane))
                        .or_default() += 1;
                }
            }
        }
        Ok(counts
            .into_iter()
            .map(|((at, lane), misses)| NoteMiss { at, lane, misses })
            .collect())
    }

    /// 譜面のスコアの順位（選曲のランキング）。最後まで遊んだ普通のプレイと、ほかの DTXMania から
    /// 引き継いだ記録を、スコアの高い順に `limit` 件まで（同じなら達成率の高い順、そのあと先に出した順）。
    /// 途中で終わったプレイ（STAGE FAILED と、前のバージョンが残した途中でやめたプレイ）、練習・基礎練習、
    /// 自動で叩くレーンがあったプレイ（スコアが無い）は入れない
    pub fn ranking(&self, chart_path: &str, limit: usize) -> Result<Vec<RankEntry>> {
        let mut q = self.conn.prepare(
            "SELECT s.id, s.started_at, s.chart_hash,
                 l.perfect, l.great, l.good, l.poor, l.miss, l.stray, l.max_combo, l.completed,
                 p.score, p.rate, p.progress, p.cleared,
                 s.kind
             FROM sessions s
             JOIN charts c ON c.id = s.chart_id
             JOIN laps l ON l.session_id = s.id AND l.lap = 0
             JOIN play_scores p ON p.session_id = s.id
             WHERE c.path = ?1 AND s.kind IN ('play', 'imported') AND p.cleared
             ORDER BY p.score DESC, p.rate DESC, s.started_at, s.id
             LIMIT ?2",
        )?;
        q.query_map(params![chart_path, limit as i64], |row| {
            let kind: String = row.get(15)?;
            Ok(RankEntry {
                entry: play_entry(row)?,
                replay: kind == SessionKind::Play.name(),
            })
        })?
        .collect()
    }

    /// 普通のプレイ（引き継いだ記録も）1 回を消す。音符ごとの結果も消えるので、リプレイも見られなくなる。
    /// 消したら true（練習や、もう無い番号なら何もしない）。
    /// 遊んだ時間は、その日に練習した時間として残す
    pub fn delete_play(&mut self, session_id: i64) -> Result<bool> {
        let tx = self.conn.transaction()?;
        let found = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM sessions WHERE id = ?1 AND kind IN ('play', 'imported'))",
            params![session_id],
            |row| row.get::<_, bool>(0),
        )?;
        if !found {
            return Ok(false);
        }
        for sql in [
            "DELETE FROM hits WHERE lap_id IN (SELECT id FROM laps WHERE session_id = ?1)",
            "DELETE FROM strays WHERE lap_id IN (SELECT id FROM laps WHERE session_id = ?1)",
            "DELETE FROM laps WHERE session_id = ?1",
            "DELETE FROM play_scores WHERE session_id = ?1",
            "UPDATE play_time SET session_id = NULL WHERE session_id = ?1",
            "DELETE FROM sessions WHERE id = ?1",
        ] {
            tx.execute(sql, params![session_id])?;
        }
        tx.commit()?;
        Ok(true)
    }

    /// セッション `session_id` が譜面のランキング（[`Records::ranking`] と同じ並び）の何位か（1 から）。
    /// ランキングに入らないプレイ（途中で終わったプレイ・練習・基礎練習・スコアの無いプレイ・ほかの譜面）は None
    pub fn ranking_place(&self, chart_path: &str, session_id: i64) -> Result<Option<usize>> {
        self.conn
            .query_row(
                "SELECT place FROM (
                     SELECT s.id,
                         ROW_NUMBER() OVER (
                             ORDER BY p.score DESC, p.rate DESC, s.started_at, s.id
                         ) AS place
                     FROM sessions s
                     JOIN charts c ON c.id = s.chart_id
                     JOIN laps l ON l.session_id = s.id AND l.lap = 0
                     JOIN play_scores p ON p.session_id = s.id
                     WHERE c.path = ?1 AND s.kind IN ('play', 'imported') AND p.cleared
                 )
                 WHERE id = ?2",
                params![chart_path, session_id],
                |row| row.get::<_, i64>(0),
            )
            .optional()
            .map(|place| place.map(|p| p as usize))
    }

    /// 普通のプレイ 1 回の、音符ごとの結果と空打ち（リプレイに使う）。無いか普通のプレイでなければ None
    pub fn play_takes(&self, session_id: i64) -> Result<Option<PlayTakes>> {
        let mut q = self.conn.prepare(
            "SELECT s.id, s.started_at, s.chart_hash,
                 l.perfect, l.great, l.good, l.poor, l.miss, l.stray, l.max_combo, l.completed,
                 p.score, p.rate, p.progress, p.cleared,
                 c.path, s.settings, l.id
             FROM sessions s
             JOIN charts c ON c.id = s.chart_id
             JOIN laps l ON l.session_id = s.id AND l.lap = 0
             LEFT JOIN play_scores p ON p.session_id = s.id
             WHERE s.id = ?1 AND s.kind = 'play'",
        )?;
        let mut rows = q.query(params![session_id])?;
        let Some(row) = rows.next()? else {
            return Ok(None);
        };
        let entry = play_entry(row)?;
        let chart_path: String = row.get(15)?;
        let settings: String = row.get(16)?;
        let lap_id: i64 = row.get(17)?;
        let mut q = self.conn.prepare(
            "SELECT measure, pos_num, pos_den, lane, judgement, offset_ms, velocity,
                 articulation, hh_pedal, beat_pos
             FROM hits WHERE lap_id = ?1 ORDER BY rowid",
        )?;
        let hits = q
            .query_map(params![lap_id], |row| {
                Ok((
                    NotePos::new(row.get(0)?, row.get(1)?, row.get(2)?),
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, Option<f64>>(5)?,
                    row.get::<_, Option<u8>>(6)?,
                    row.get::<_, Option<String>>(7)?,
                    row.get::<_, Option<u8>>(8)?,
                    row.get::<_, Option<f64>>(9)?,
                ))
            })?
            .collect::<Result<Vec<_>>>()?
            .into_iter()
            .filter_map(
                |(at, lane, judgement, offset_ms, velocity, art, hh_pedal, beat_pos)| {
                    Some(NoteHit {
                        at,
                        lane: DrumLane::from_name(&lane)?,
                        judgement: Judgement::from_name(&judgement)?,
                        offset_ms,
                        velocity,
                        articulation: art.as_deref().and_then(Articulation::from_name),
                        hh_pedal,
                        beat_pos,
                    })
                },
            )
            .collect();
        let mut q = self.conn.prepare(
            "SELECT at_ms, lane, velocity, articulation, hh_pedal
             FROM strays WHERE lap_id = ?1 ORDER BY rowid",
        )?;
        let strays = q
            .query_map(params![lap_id], |row| {
                Ok((
                    row.get::<_, f64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, u8>(2)?,
                    row.get::<_, Option<String>>(3)?,
                    row.get::<_, Option<u8>>(4)?,
                ))
            })?
            .collect::<Result<Vec<_>>>()?
            .into_iter()
            .filter_map(|(at_ms, lane, velocity, art, hh_pedal)| {
                Some(StrayHit {
                    at_ms,
                    lane: DrumLane::from_name(&lane)?,
                    velocity,
                    articulation: art.as_deref().and_then(Articulation::from_name),
                    hh_pedal,
                })
            })
            .collect();
        Ok(Some(PlayTakes {
            entry,
            chart_path,
            settings,
            hits,
            strays,
        }))
    }

    /// 等速（100%）で叩いた周の番号と種類。新しい順（[`recent_results`](Self::recent_results) を見る）
    fn recent_lap_ids(
        &self,
        chart_path: &str,
        plays: usize,
        practice_laps: usize,
        before: Option<i64>,
    ) -> Result<Vec<(i64, SessionKind)>> {
        let mut laps = self.conn.prepare(
            "SELECT id, kind FROM (
                 SELECT l.id, s.kind, s.started_at, s.id AS session, l.lap,
                     ROW_NUMBER() OVER (
                         PARTITION BY s.kind
                         ORDER BY s.started_at DESC, s.id DESC, l.lap DESC
                     ) AS n
                 FROM laps l
                 JOIN sessions s ON s.id = l.session_id
                 JOIN charts c ON c.id = s.chart_id
                 WHERE c.path = ?1 AND abs(l.speed - 1.0) < 1e-6
                     AND (?4 IS NULL OR s.started_at < ?4)
             )
             WHERE (kind = 'play' AND n <= ?2) OR (kind = 'practice' AND n <= ?3)
             ORDER BY started_at DESC, session DESC, lap DESC",
        )?;
        let ids = laps
            .query_map(
                params![chart_path, plays as i64, practice_laps as i64, before],
                |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)),
            )?
            .collect::<Result<Vec<_>>>()?;
        Ok(ids
            .into_iter()
            .filter_map(|(id, kind)| SessionKind::from_name(&kind).map(|kind| (id, kind)))
            .collect())
    }
}

/// [`Records::plays`] と [`Records::play_takes`] の行の頭 15 列を読む
fn play_entry(row: &rusqlite::Row) -> Result<PlayEntry> {
    let hash: String = row.get(2)?;
    let score: Option<i64> = row.get(11)?;
    let score = match score {
        Some(score) => Some(PlayScore {
            score,
            rate: row.get(12)?,
            progress: row.get(13)?,
            cleared: row.get(14)?,
        }),
        None => None,
    };
    Ok(PlayEntry {
        session_id: row.get(0)?,
        started_at: row.get(1)?,
        chart_hash: u64::from_str_radix(&hash, 16).ok(),
        tally: Tally {
            perfect: row.get(3)?,
            great: row.get(4)?,
            good: row.get(5)?,
            poor: row.get(6)?,
            miss: row.get(7)?,
            stray: row.get(8)?,
            max_combo: row.get(9)?,
            ..Default::default()
        },
        completed: row.get(10)?,
        score,
    })
}

/// セッションを 1 つ書く（譜面が無ければ足す）。返すのはセッションの番号
fn insert_session(tx: &Transaction, chart: &ChartKey, session: &Session) -> Result<i64> {
    let chart_id = upsert_chart(tx, chart, session.started_at)?;
    tx.execute(
        "INSERT INTO sessions (chart_id, kind, started_at, chart_hash, settings)
             VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            chart_id,
            session.kind.name(),
            session.started_at,
            hash_text(chart.hash),
            session.settings
        ],
    )?;
    let session_id = tx.last_insert_rowid();
    for (i, lap) in session.laps.iter().enumerate() {
        insert_lap(tx, session_id, i, lap)?;
    }
    if let Some(p) = &session.score {
        tx.execute(
            "INSERT INTO play_scores (session_id, score, rate, progress, cleared)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
            params![session_id, p.score, p.rate, p.progress, p.cleared],
        )?;
    }
    if let Some(c) = session.clear {
        tx.execute(
                "INSERT INTO clears (chart_id, session_id, first_measure, last_measure, speed, cleared_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![chart_id, session_id, c.first, c.last, c.speed, session.started_at],
            )?;
    }
    Ok(session_id)
}

fn upsert_chart(tx: &Transaction, chart: &ChartKey, now: i64) -> Result<i64> {
    tx.query_row(
        "INSERT INTO charts (path, title, artist, hash, hash_changed_at)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(path) DO UPDATE SET
             title = excluded.title,
             artist = excluded.artist,
             hash_changed_at = CASE WHEN charts.hash = excluded.hash
                 THEN charts.hash_changed_at ELSE excluded.hash_changed_at END,
             hash = excluded.hash
         RETURNING id",
        params![
            chart.path,
            chart.title,
            chart.artist,
            hash_text(chart.hash),
            now
        ],
        |row| row.get(0),
    )
}

fn insert_lap(tx: &Transaction, session_id: i64, index: usize, lap: &Lap) -> Result<()> {
    let t = &lap.tally;
    tx.execute(
        "INSERT INTO laps (session_id, lap, speed, completed, passed,
             perfect, great, good, poor, miss, stray, max_combo, offset_mean_ms, offset_sd_ms)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
        params![
            session_id,
            index as i64,
            lap.speed,
            lap.completed,
            lap.passed,
            t.perfect,
            t.great,
            t.good,
            t.poor,
            t.miss,
            t.stray,
            t.max_combo,
            lap.offset_mean_ms,
            lap.offset_sd_ms
        ],
    )?;
    let lap_id = tx.last_insert_rowid();
    let mut hit = tx.prepare_cached(
        "INSERT INTO hits (lap_id, measure, pos_num, pos_den, lane, judgement,
             offset_ms, velocity, articulation, hh_pedal, beat_pos)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
    )?;
    for h in &lap.hits {
        hit.execute(params![
            lap_id,
            h.at.measure,
            h.at.num,
            h.at.den,
            h.lane.name(),
            h.judgement.name(),
            h.offset_ms,
            h.velocity,
            h.articulation.map(Articulation::name),
            h.hh_pedal,
            h.beat_pos
        ])?;
    }
    let mut stray = tx.prepare_cached(
        "INSERT INTO strays (lap_id, at_ms, lane, velocity, articulation, hh_pedal)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
    )?;
    for s in &lap.strays {
        stray.execute(params![
            lap_id,
            s.at_ms,
            s.lane.name(),
            s.velocity,
            s.articulation.map(Articulation::name),
            s.hh_pedal
        ])?;
    }
    Ok(())
}

fn hash_text(hash: u64) -> String {
    format!("{hash:016x}")
}

/// 譜面のハッシュ（[`hash_bytes`]）。シンバルのチョークの行は入れない（結果の画面から拾ったチョークを
/// 書き足しても、記録・ランキング・リプレイは同じ譜面のままにする）
pub fn chart_hash(bytes: &[u8]) -> u64 {
    hash_bytes(&dtx::without_choke_lines(bytes))
}

/// ファイルの中身のハッシュ（FNV-1a 64 ビット）。Rust の版が変わっても値が変わらないものを使う
pub fn hash_bytes(bytes: &[u8]) -> u64 {
    const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01b3;
    bytes
        .iter()
        .fold(OFFSET, |h, &b| (h ^ u64::from(b)).wrapping_mul(PRIME))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chart(hash: u64) -> ChartKey<'static> {
        ChartKey {
            path: "songs/a/master.dtx",
            title: "A",
            artist: "someone",
            hash,
        }
    }

    fn hit(measure: u32, judgement: Judgement) -> NoteHit {
        NoteHit {
            at: NotePos::new(measure, 1, 4),
            lane: DrumLane::SD,
            judgement,
            offset_ms: (judgement != Judgement::Miss).then_some(-3.5),
            velocity: (judgement != Judgement::Miss).then_some(90),
            articulation: Some(Articulation::Rim),
            hh_pedal: None,
            beat_pos: Some(0.25),
        }
    }

    fn play(started_at: i64, speed: f64, hits: Vec<NoteHit>) -> Session {
        Session {
            kind: SessionKind::Play,
            started_at,
            settings: "{}".into(),
            laps: vec![Lap {
                speed,
                completed: true,
                passed: None,
                tally: Tally::default(),
                offset_mean_ms: None,
                offset_sd_ms: None,
                hits,
                strays: vec![StrayHit {
                    at_ms: 1234.5,
                    lane: DrumLane::HH,
                    velocity: 40,
                    articulation: Some(Articulation::Bow),
                    hh_pedal: Some(10),
                }],
            }],
            clear: None,
            score: None,
        }
    }

    #[test]
    fn chart_hashes_leave_out_the_choke_lines() {
        let chart: &[u8] = b"#BPM 120\r\n#00116: 01\r\n";
        // チョークが無ければ中身のハッシュそのもの（前に残した記録と同じ値）
        assert_eq!(chart_hash(chart), hash_bytes(chart));
        let with_chokes =
            dtx::append_chokes(chart, &[(dtx::DrumLane::CY, dtx::NotePos::new(1, 1, 2))]);
        assert_ne!(hash_bytes(&with_chokes), hash_bytes(chart));
        assert_eq!(chart_hash(&with_chokes), chart_hash(chart));
    }

    #[test]
    fn known_hashes() {
        assert_eq!(hash_bytes(b""), 0xcbf29ce484222325);
        assert_eq!(hash_bytes(b"a"), 0xaf63dc4c8601ec8c);
    }

    #[test]
    fn new_database_has_the_latest_schema() {
        let r = Records::open_in_memory().unwrap();
        assert_eq!(r.schema_version().unwrap(), MIGRATIONS.len());
    }

    #[test]
    fn recent_results_are_newest_first_at_normal_speed() {
        let mut r = Records::open_in_memory().unwrap();
        r.save(&chart(1), &play(100, 1.0, vec![hit(1, Judgement::Miss)]))
            .unwrap();
        r.save(&chart(1), &play(200, 0.7, vec![hit(2, Judgement::Good)]))
            .unwrap();
        r.save(
            &chart(1),
            &play(
                300,
                1.0,
                vec![hit(3, Judgement::Perfect), hit(4, Judgement::Great)],
            ),
        )
        .unwrap();
        let got: Vec<Vec<NoteResult>> = r
            .recent_results("songs/a/master.dtx", 10, 10, None)
            .unwrap()
            .into_iter()
            .map(|l| l.results)
            .collect();
        // 70% の周は数えない
        assert_eq!(
            got,
            vec![
                vec![
                    NoteResult {
                        measure: 3,
                        judgement: Judgement::Perfect
                    },
                    NoteResult {
                        measure: 4,
                        judgement: Judgement::Great
                    },
                ],
                vec![NoteResult {
                    measure: 1,
                    judgement: Judgement::Miss
                }],
            ]
        );
        assert_eq!(
            r.recent_results("songs/a/master.dtx", 1, 0, None)
                .unwrap()
                .len(),
            1
        );
        assert!(
            r.recent_results("other.dtx", 10, 10, None)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn note_misses_count_poor_and_miss_per_note() {
        let mut r = Records::open_in_memory().unwrap();
        r.save(&chart(1), &play(100, 1.0, vec![hit(1, Judgement::Miss)]))
            .unwrap();
        r.save(
            &chart(1),
            &play(
                200,
                1.0,
                vec![hit(1, Judgement::Poor), hit(2, Judgement::Great)],
            ),
        )
        .unwrap();
        // 70% の周は数えない
        r.save(&chart(1), &play(300, 0.7, vec![hit(2, Judgement::Miss)]))
            .unwrap();
        let got = r
            .recent_note_misses("songs/a/master.dtx", 10, 10, None)
            .unwrap();
        assert_eq!(
            got,
            vec![NoteMiss {
                at: NotePos::new(1, 1, 4),
                lane: DrumLane::SD,
                misses: 2,
            }]
        );
        // 直近 1 回だけなら 1 回
        let got = r
            .recent_note_misses("songs/a/master.dtx", 1, 0, None)
            .unwrap();
        assert_eq!(got[0].misses, 1);
    }

    #[test]
    fn practice_laps_are_limited_separately() {
        let mut r = Records::open_in_memory().unwrap();
        r.save(&chart(1), &play(100, 1.0, vec![hit(1, Judgement::Miss)]))
            .unwrap();
        let mut practice = play(200, 1.0, vec![hit(7, Judgement::Good)]);
        practice.kind = SessionKind::Practice;
        let lap = practice.laps[0].clone();
        practice.laps.push(Lap {
            hits: vec![hit(8, Judgement::Perfect)],
            ..lap.clone()
        });
        practice.laps.push(Lap {
            speed: 0.7,
            hits: vec![hit(9, Judgement::Perfect)],
            ..lap
        });
        r.save(&chart(1), &practice).unwrap();
        let got: Vec<(SessionKind, u32)> = r
            .recent_results("songs/a/master.dtx", 10, 10, None)
            .unwrap()
            .into_iter()
            .map(|l| (l.kind, l.results[0].measure))
            .collect();
        // 新しい順（同じ練習の中は後の周が先）。70% の周は入らない
        assert_eq!(
            got,
            vec![
                (SessionKind::Practice, 8),
                (SessionKind::Practice, 7),
                (SessionKind::Play, 1)
            ]
        );
        // 練習は 1 周まで、プレイは別に数える
        let got: Vec<SessionKind> = r
            .recent_results("songs/a/master.dtx", 10, 1, None)
            .unwrap()
            .into_iter()
            .map(|l| l.kind)
            .collect();
        assert_eq!(got, vec![SessionKind::Practice, SessionKind::Play]);
    }

    #[test]
    fn hits_and_strays_keep_their_details() {
        let mut r = Records::open_in_memory().unwrap();
        r.save(&chart(1), &play(100, 1.0, vec![hit(5, Judgement::Good)]))
            .unwrap();
        let row: (u32, u32, u32, String, String, f64, u8, String) = r
            .conn
            .query_row(
                "SELECT measure, pos_num, pos_den, lane, judgement, offset_ms, velocity, articulation
                 FROM hits",
                [],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                        row.get(6)?,
                        row.get(7)?,
                    ))
                },
            )
            .unwrap();
        assert_eq!(
            row,
            (5, 1, 4, "SD".into(), "GOOD".into(), -3.5, 90, "rim".into())
        );
        let stray: (f64, String, Option<u8>) = r
            .conn
            .query_row("SELECT at_ms, lane, hh_pedal FROM strays", [], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            })
            .unwrap();
        assert_eq!(stray, (1234.5, "HH".into(), Some(10)));
    }

    #[test]
    fn ranking_lists_scores_highest_first_and_plays_keep_their_takes() {
        let mut r = Records::open_in_memory().unwrap();
        let scored = |started_at, score, rate, hits| {
            let mut p = play(started_at, 1.0, hits);
            p.score = Some(PlayScore {
                score,
                rate,
                progress: "1".repeat(PROGRESS_SECTIONS),
                cleared: true,
            });
            p
        };
        let low = r
            .save(
                &chart(7),
                &scored(100, 500, 10.0, vec![hit(2, Judgement::Perfect)]),
            )
            .unwrap();
        let mut top = scored(
            200,
            1000,
            12.5,
            vec![hit(3, Judgement::Good), hit(4, Judgement::Miss)],
        );
        top.settings = "{\"input_offset_ms\":-5}".into();
        top.laps[0].tally.miss = 1;
        let new = r.save(&chart(7), &top).unwrap();
        // 同じスコアなら達成率の高い方が上
        let tie = r
            .save(&chart(7), &scored(250, 500, 11.0, Vec::new()))
            .unwrap();
        // ほかの DTXMania から引き継いだ記録は入るがリプレイは無い
        let mut imported = scored(50, 800, 11.5, Vec::new());
        imported.kind = SessionKind::Imported;
        let imported = r.save(&chart(7), &imported).unwrap();
        // 自動で叩くレーンがあったプレイ（スコアが無い）と練習は入れない
        let auto = r.save(&chart(7), &play(300, 1.0, Vec::new())).unwrap();
        let mut practice = scored(400, 2000, 20.0, vec![hit(5, Judgement::Perfect)]);
        practice.kind = SessionKind::Practice;
        let practice = r.save(&chart(7), &practice).unwrap();
        // 途中で終わったプレイは、スコアが高くても入れない
        let mut stopped = scored(500, 3000, 30.0, vec![hit(6, Judgement::Perfect)]);
        stopped.laps[0].completed = false;
        stopped.score.as_mut().unwrap().cleared = false;
        let stopped = r.save(&chart(7), &stopped).unwrap();

        let list = r.ranking("songs/a/master.dtx", 10).unwrap();
        assert_eq!(
            list.iter()
                .map(|e| (e.entry.session_id, e.replay))
                .collect::<Vec<_>>(),
            vec![(new, true), (imported, false), (tie, true), (low, true)]
        );
        assert_eq!(list[0].entry.chart_hash, Some(7));
        assert_eq!(list[0].entry.tally.miss, 1);
        assert_eq!(list[0].entry.score.as_ref().map(|s| s.score), Some(1000));
        assert_eq!(r.ranking("songs/a/master.dtx", 1).unwrap().len(), 1);
        assert!(r.ranking("songs/b/master.dtx", 10).unwrap().is_empty());
        // 何位かは、件数で切らない同じ並びで数える
        let place = |id| r.ranking_place("songs/a/master.dtx", id).unwrap();
        assert_eq!(
            [new, imported, tie, low].map(place),
            [Some(1), Some(2), Some(3), Some(4)]
        );
        // ランキングに入らないプレイとほかの譜面は None
        assert_eq!([auto, practice, stopped].map(place), [None; 3]);
        assert_eq!(r.ranking_place("songs/b/master.dtx", new).unwrap(), None);

        let takes = r.play_takes(new).unwrap().unwrap();
        assert_eq!(takes.chart_path, "songs/a/master.dtx");
        assert_eq!(takes.settings, "{\"input_offset_ms\":-5}");
        assert_eq!(
            takes.hits,
            vec![hit(3, Judgement::Good), hit(4, Judgement::Miss)]
        );
        assert_eq!(takes.strays, play(0, 1.0, Vec::new()).laps[0].strays);
        assert!(r.play_takes(practice).unwrap().is_none());
        assert!(r.play_takes(9999).unwrap().is_none());
    }

    #[test]
    fn edited_chart_updates_its_hash() {
        let mut r = Records::open_in_memory().unwrap();
        r.save(&chart(1), &play(100, 1.0, vec![])).unwrap();
        r.save(&chart(1), &play(200, 1.0, vec![])).unwrap();
        r.save(&chart(2), &play(300, 1.0, vec![])).unwrap();
        let (count, hash, changed): (i64, String, i64) = r
            .conn
            .query_row(
                "SELECT count(*), hash, hash_changed_at FROM charts",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap();
        assert_eq!(
            (count, hash.as_str(), changed),
            (1, "0000000000000002", 300)
        );
        // セッションには遊んだときのハッシュが残る
        let hashes: Vec<String> = r
            .conn
            .prepare("SELECT chart_hash FROM sessions ORDER BY id")
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_>>()
            .unwrap();
        assert_eq!(
            hashes,
            vec!["0000000000000001", "0000000000000001", "0000000000000002"]
        );
    }

    #[test]
    fn reopening_a_file_keeps_the_records() {
        let path = std::env::temp_dir().join(format!(
            "dtxmaniast-records-test-{}.sqlite",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        {
            let mut r = Records::open(&path).unwrap();
            r.save(&chart(1), &play(100, 1.0, vec![hit(1, Judgement::Miss)]))
                .unwrap();
        }
        let r = Records::open(&path).unwrap();
        assert_eq!(r.schema_version().unwrap(), MIGRATIONS.len());
        assert_eq!(
            r.recent_results("songs/a/master.dtx", 10, 10, None)
                .unwrap()
                .len(),
            1
        );
        drop(r);
        let _ = std::fs::remove_file(&path);
    }
    #[test]
    fn results_before_a_time() {
        let mut r = Records::open_in_memory().unwrap();
        r.save(&chart(1), &play(100, 1.0, vec![hit(1, Judgement::Miss)]))
            .unwrap();
        r.save(&chart(1), &play(200, 1.0, vec![hit(2, Judgement::Miss)]))
            .unwrap();
        let got: Vec<u32> = r
            .recent_results("songs/a/master.dtx", 10, 10, Some(200))
            .unwrap()
            .into_iter()
            .map(|l| l.results[0].measure)
            .collect();
        assert_eq!(got, vec![1]);
    }

    #[test]
    fn clears_and_overcoming() {
        let mut r = Records::open_in_memory().unwrap();
        let mut practice = play(100, 1.0, vec![hit(3, Judgement::Perfect)]);
        practice.kind = SessionKind::Practice;
        practice.clear = Some(SectionClear {
            first: 3,
            last: 4,
            speed: 1.0,
        });
        r.save(&chart(1), &practice).unwrap();
        practice.started_at = 200;
        r.save(&chart(1), &practice).unwrap();
        let c = r.clears("songs/a/master.dtx").unwrap();
        assert_eq!(c.len(), 2);
        assert_eq!((c[0].first, c[0].last, c[0].cleared_at), (3, 4, 100));
        assert_eq!(c[0].overcome, None);
        // 同じ区間のまだ克服していないクリアをまとめて書き換える
        assert_eq!(
            r.mark_overcome("songs/a/master.dtx", 3, 4, 300, Some(0.5), Some(0.1))
                .unwrap(),
            2
        );
        assert_eq!(
            r.mark_overcome("songs/a/master.dtx", 3, 4, 400, None, None)
                .unwrap(),
            0
        );
        let c = r.clears("songs/a/master.dtx").unwrap();
        assert_eq!(c[1].overcome, Some((300, Some(0.5), Some(0.1))));
        assert!(r.clears("other.dtx").unwrap().is_empty());
    }

    #[test]
    fn timed_hits_across_charts_at_normal_speed() {
        let mut r = Records::open_in_memory().unwrap();
        let other = ChartKey {
            path: "songs/b/master.dtx",
            ..chart(9)
        };
        r.save(&chart(1), &play(100, 1.0, vec![hit(1, Judgement::Good)]))
            .unwrap();
        r.save(&other, &play(200, 1.0, vec![hit(1, Judgement::Great)]))
            .unwrap();
        // 70% の周、見逃し、拍の位置の無い記録は入らない
        r.save(&chart(1), &play(300, 0.7, vec![hit(1, Judgement::Good)]))
            .unwrap();
        let mut old = hit(1, Judgement::Good);
        old.beat_pos = None;
        r.save(
            &chart(1),
            &play(400, 1.0, vec![old, hit(2, Judgement::Miss)]),
        )
        .unwrap();
        let hits = r.recent_timed_hits(10).unwrap();
        assert_eq!(
            hits,
            vec![
                TimedHit {
                    lane: DrumLane::SD,
                    beat_pos: 0.25,
                    offset_ms: -3.5
                };
                2
            ]
        );
        // 直近 3 回（300・400 と 200）だけなら 1 打
        assert_eq!(r.recent_timed_hits(3).unwrap().len(), 1);
    }

    #[test]
    fn drills_are_listed_and_stay_out_of_the_song_tendencies() {
        let mut r = Records::open_in_memory().unwrap();
        let drill = ChartKey {
            path: "drill:paradiddle",
            ..chart(5)
        };
        r.save(&chart(1), &play(100, 1.0, vec![hit(1, Judgement::Good)]))
            .unwrap();
        let mut d = play(200, 1.0, vec![hit(1, Judgement::Perfect)]);
        d.kind = SessionKind::Drill;
        d.settings = r#"{"drill":"paradiddle","best_bpm":90}"#.into();
        r.save(&drill, &d).unwrap();
        let got = r.drill_sessions().unwrap();
        assert_eq!(
            got,
            vec![DrillSession {
                chart_path: "drill:paradiddle".into(),
                started_at: 200,
                settings: d.settings.clone(),
            }]
        );
        // ドリルの打撃は、曲を通した叩き方のくせに入れない（直近 1 回がドリルでも、曲の 1 打だけ）
        assert_eq!(r.recent_timed_hits(1).unwrap().len(), 1);
        assert_eq!(r.recent_timed_hits(10).unwrap().len(), 1);
    }

    fn scored(started_at: i64, score: i64, rate: f64, progress: &str, cleared: bool) -> Session {
        Session {
            score: Some(PlayScore {
                score,
                rate,
                progress: progress.to_owned(),
                cleared,
            }),
            ..play(started_at, 1.0, vec![hit(1, Judgement::Perfect)])
        }
    }

    #[test]
    fn imported_sessions_count_and_files_are_remembered() {
        let mut r = Records::open_in_memory().unwrap();
        let file = "songs/a/master.dtx.score.ini";
        assert!(r.imported_files().unwrap().is_empty());
        let all2 = "2".repeat(64);
        let mut nx = scored(50, 700_000, 80.0, &all2, true);
        nx.kind = SessionKind::Imported;
        nx.laps[0].hits.clear();
        r.import(file, &chart(1), &[nx], 999).unwrap();
        assert!(r.imported_files().unwrap().contains(file));
        let b = r.best_score("songs/a/master.dtx", None).unwrap();
        assert_eq!((b.rate, b.score), (Some(80.0), Some(700_000)));
        assert_eq!(r.cleared_plays().unwrap().len(), 1);
        // 苦手の分析（直近の周）には入れない
        assert!(
            r.recent_results("songs/a/master.dtx", 5, 5, None)
                .unwrap()
                .is_empty()
        );
        // 中身が無くても、読んだことは残す（次に開いたとき読み直さない）
        r.import("b.dtx.score.ini", &chart(2), &[], 999).unwrap();
        assert_eq!(r.imported_files().unwrap().len(), 2);
    }

    #[test]
    fn best_score_takes_the_best_rate_of_cleared_plays() {
        let mut r = Records::open_in_memory().unwrap();
        let path = "songs/a/master.dtx";
        assert_eq!(
            r.best_score(path, None).unwrap(),
            BestScore {
                rate: None,
                score: None,
                progress: None
            }
        );
        let half = format!("{}{}", "1".repeat(32), "0".repeat(32));
        let most = format!("{}{}", "2".repeat(40), "0".repeat(24));
        let all1 = "1".repeat(64);
        let all2 = "2".repeat(64);
        // 途中で終わったプレイだけなら、進み具合のバーだけ（一番先までたどり着いたもの）
        r.save(&chart(1), &scored(100, 10_000, 30.0, &half, false))
            .unwrap();
        r.save(&chart(1), &scored(200, 20_000, 40.0, &most, false))
            .unwrap();
        let b = r.best_score(path, None).unwrap();
        assert_eq!((b.rate, b.score), (None, None));
        assert_eq!(b.progress.as_deref(), Some(most.as_str()));
        // 最後まで遊んだプレイがあれば、達成率が一番高いもの（同じなら先のもの）
        let s3 = r
            .save(&chart(1), &scored(300, 500_000, 70.5, &all1, true))
            .unwrap();
        r.save(&chart(1), &scored(400, 400_000, 60.0, &all2, true))
            .unwrap();
        let s5 = r
            .save(&chart(1), &scored(500, 600_000, 70.5, &all2, true))
            .unwrap();
        let b = r.best_score(path, None).unwrap();
        assert_eq!(b.rate, Some(70.5));
        assert_eq!(b.score, Some(600_000));
        assert_eq!(b.progress.as_deref(), Some(all1.as_str()));
        // 前のプレイだけから
        let b = r.best_score(path, Some(s5)).unwrap();
        assert_eq!(b.score, Some(500_000));
        let b = r.best_score(path, Some(s3)).unwrap();
        assert_eq!(b.rate, None);
        // スコアの無い練習やほかの譜面は数えない
        assert_eq!(r.best_score("other.dtx", None).unwrap().score, None);
    }

    #[test]
    fn cleared_rates_are_newest_first_and_skip_the_unfinished() {
        let mut r = Records::open_in_memory().unwrap();
        let path = "songs/a/master.dtx";
        assert!(r.cleared_rates(path, None, 9).unwrap().is_empty());
        let bar = "2".repeat(64);
        for (at, rate, cleared) in [
            (100, 60.0, true),
            (200, 20.0, false),
            (300, 72.5, true),
            (400, 70.0, true),
        ] {
            r.save(&chart(1), &scored(at, 1, rate, &bar, cleared))
                .unwrap();
        }
        // 区間練習は数えない
        r.save(&chart(1), &play(450, 1.0, Vec::new())).unwrap();
        let now = r
            .save(&chart(1), &scored(500, 1, 80.0, &bar, true))
            .unwrap();
        assert_eq!(
            r.cleared_rates(path, Some(now), 9).unwrap(),
            [70.0, 72.5, 60.0]
        );
        assert_eq!(r.cleared_rates(path, None, 2).unwrap(), [80.0, 70.0]);
        assert!(r.cleared_rates("other.dtx", None, 9).unwrap().is_empty());
    }

    #[test]
    fn whole_song_practice_is_compared_at_the_same_speed_only() {
        let mut r = Records::open_in_memory().unwrap();
        let path = "songs/a/master.dtx";
        // 判定の数で見分けられるよう、1 件ごとに PERFECT の数を変える
        let through = |speed: f64, perfect: u32, settings: &str| {
            let mut s = play(i64::from(perfect) * 100, speed, Vec::new());
            s.kind = SessionKind::Practice;
            s.settings = settings.to_owned();
            s.laps[0].tally.perfect = perfect;
            s
        };
        let way = "{\"section\":[0,8],\"way\":\"through\"}";
        r.save(&chart(1), &through(0.8, 1, way)).unwrap();
        r.save(&chart(1), &through(0.8, 2, way)).unwrap();
        // 速さの違うもの、自動で叩くレーンがあったもの、区間の練習、ふつうのプレイ、途中までのものは数えない
        r.save(&chart(1), &through(0.7, 3, way)).unwrap();
        let auto = "{\"auto\":[\"BD\"],\"way\":\"through\"}";
        r.save(&chart(1), &through(0.8, 4, auto)).unwrap();
        r.save(&chart(1), &through(0.8, 5, "{}")).unwrap();
        r.save(&chart(1), &play(600, 0.8, Vec::new())).unwrap();
        let mut stopped = through(0.8, 7, way);
        stopped.laps[0].completed = false;
        r.save(&chart(1), &stopped).unwrap();
        let now = r.save(&chart(1), &through(0.8, 8, way)).unwrap();
        let perfects = |before| -> Vec<u32> {
            let all = r.through_tallies(path, 0.8, before).unwrap();
            all.iter().map(|t| t.perfect).collect()
        };
        assert_eq!(perfects(Some(now)), [2, 1]);
        assert_eq!(perfects(None), [8, 2, 1]);
        // 等速の記録（苦手な小節など）には、ゆっくり叩いたものは入らない
        assert!(r.recent_results(path, 10, 10, None).unwrap().is_empty());
    }

    #[test]
    fn favorites_are_kept_per_chart() {
        let mut r = Records::open_in_memory().unwrap();
        assert!(r.favorites().unwrap().is_empty());
        r.set_favorite(&["a/bas.dtx", "a/mas.dtx"], true, 100)
            .unwrap();
        r.set_favorite(&["b/mas.dtx"], true, 200).unwrap();
        let mut all = r.favorites().unwrap();
        all.sort();
        assert_eq!(
            all,
            [
                ("a/bas.dtx".to_owned(), 100),
                ("a/mas.dtx".to_owned(), 100),
                ("b/mas.dtx".to_owned(), 200)
            ]
        );
        // 外して入れ直すと、入れた時刻も新しくなる
        r.set_favorite(&["a/bas.dtx", "a/mas.dtx"], false, 300)
            .unwrap();
        assert_eq!(r.favorites().unwrap(), [("b/mas.dtx".to_owned(), 200)]);
        r.set_favorite(&["b/mas.dtx"], true, 400).unwrap();
        assert_eq!(r.favorites().unwrap(), [("b/mas.dtx".to_owned(), 400)]);
    }

    #[test]
    fn song_offsets_are_kept_per_chart() {
        let mut r = Records::open_in_memory().unwrap();
        assert_eq!(r.song_offset("a/bas.dtx").unwrap(), None);
        r.set_song_offset(&["a/bas.dtx", "a/mas.dtx"], 12.0, 100)
            .unwrap();
        assert_eq!(r.song_offset("a/bas.dtx").unwrap(), Some(12.0));
        assert_eq!(r.song_offset("a/mas.dtx").unwrap(), Some(12.0));
        r.set_song_offset(&["a/bas.dtx", "a/mas.dtx"], -4.0, 200)
            .unwrap();
        assert_eq!(r.song_offset("a/mas.dtx").unwrap(), Some(-4.0));
        // 0 にしたら消す（決めていないのと同じ）
        r.set_song_offset(&["a/bas.dtx"], 0.0, 300).unwrap();
        assert_eq!(r.song_offset("a/bas.dtx").unwrap(), None);
        assert_eq!(r.song_offset("a/mas.dtx").unwrap(), Some(-4.0));
    }

    #[test]
    fn song_kits_are_kept_per_chart_and_module() {
        let mut r = Records::open_in_memory().unwrap();
        assert_eq!(r.song_kit("a/bas.dtx", "roland-v51").unwrap(), None);
        r.set_song_kit(&["a/bas.dtx", "a/mas.dtx"], "roland-v51", Some(12), 100)
            .unwrap();
        assert_eq!(r.song_kit("a/bas.dtx", "roland-v51").unwrap(), Some(12));
        assert_eq!(r.song_kit("a/mas.dtx", "roland-v51").unwrap(), Some(12));
        // ほかの音源は別
        assert_eq!(r.song_kit("a/bas.dtx", "other").unwrap(), None);
        r.set_song_kit(&["a/bas.dtx", "a/mas.dtx"], "roland-v51", Some(200), 200)
            .unwrap();
        assert_eq!(r.song_kit("a/mas.dtx", "roland-v51").unwrap(), Some(200));
        // None にしたら消す（決めていないのと同じ）
        r.set_song_kit(&["a/bas.dtx"], "roland-v51", None, 300)
            .unwrap();
        assert_eq!(r.song_kit("a/bas.dtx", "roland-v51").unwrap(), None);
        assert_eq!(r.song_kit("a/mas.dtx", "roland-v51").unwrap(), Some(200));
    }

    #[test]
    fn song_mix_is_kept_for_every_chart_of_the_song() {
        let mut r = Records::open_in_memory().unwrap();
        assert_eq!(r.song_mix("a/bas.dtx").unwrap(), None);
        r.set_song_mix(&["a/bas.dtx", "a/mas.dtx"], Some("hh=-3"), 100)
            .unwrap();
        assert_eq!(r.song_mix("a/mas.dtx").unwrap().as_deref(), Some("hh=-3"));
        r.set_song_mix(&["a/bas.dtx", "a/mas.dtx"], Some("rd=2.5"), 200)
            .unwrap();
        assert_eq!(r.song_mix("a/bas.dtx").unwrap().as_deref(), Some("rd=2.5"));
        assert_eq!(r.song_mix("b/bas.dtx").unwrap(), None);
        r.set_song_mix(&["a/bas.dtx", "a/mas.dtx"], None, 300)
            .unwrap();
        assert_eq!(r.song_mix("a/mas.dtx").unwrap(), None);
    }

    #[test]
    fn song_sound_kinds_are_kept_per_chart() {
        let mut r = Records::open_in_memory().unwrap();
        assert_eq!(r.song_sound_kinds("a/bas.dtx").unwrap(), None);
        r.set_song_sound_kinds("a/bas.dtx", Some("splash=lane1"), 100)
            .unwrap();
        assert_eq!(
            r.song_sound_kinds("a/bas.dtx").unwrap().as_deref(),
            Some("splash=lane1")
        );
        assert_eq!(r.song_sound_kinds("a/mas.dtx").unwrap(), None);
        r.set_song_sound_kinds("a/bas.dtx", Some("clap=auto"), 200)
            .unwrap();
        assert_eq!(
            r.song_sound_kinds("a/bas.dtx").unwrap().as_deref(),
            Some("clap=auto")
        );
        // None にしたら消す
        r.set_song_sound_kinds("a/bas.dtx", None, 300).unwrap();
        assert_eq!(r.song_sound_kinds("a/bas.dtx").unwrap(), None);
    }

    #[test]
    fn songs_that_start_without_asking_are_kept_per_chart() {
        let mut r = Records::open_in_memory().unwrap();
        assert!(!r.song_sound_kinds_quiet("a/bas.dtx").unwrap());
        // 同じ曲の譜面すべてに書く（ほかの曲は聞くまま）
        r.set_song_sound_kinds_quiet(&["a/bas.dtx", "a/mas.dtx"], true, 100)
            .unwrap();
        assert!(r.song_sound_kinds_quiet("a/bas.dtx").unwrap());
        assert!(r.song_sound_kinds_quiet("a/mas.dtx").unwrap());
        assert!(!r.song_sound_kinds_quiet("b/mas.dtx").unwrap());
        // 2 回書いても 1 つ
        r.set_song_sound_kinds_quiet(&["a/bas.dtx"], true, 200)
            .unwrap();
        // 聞く曲に戻す
        r.set_song_sound_kinds_quiet(&["a/bas.dtx", "a/mas.dtx"], false, 300)
            .unwrap();
        assert!(!r.song_sound_kinds_quiet("a/bas.dtx").unwrap());
        assert!(!r.song_sound_kinds_quiet("a/mas.dtx").unwrap());
    }

    #[test]
    fn recent_lags_weigh_laps_by_hits() {
        let mut r = Records::open_in_memory().unwrap();
        let lap = |speed: f64, perfect: u32, poor: u32, mean: Option<f64>| Lap {
            speed,
            completed: true,
            passed: None,
            tally: Tally {
                perfect,
                poor,
                miss: 5,
                ..Default::default()
            },
            offset_mean_ms: mean,
            offset_sd_ms: None,
            hits: vec![],
            strays: vec![],
        };
        let mut a = play(100, 1.0, vec![]);
        a.settings = "{\"input_offset_ms\":3}".into();
        a.laps = vec![lap(1.0, 30, 0, Some(10.0))];
        r.save(&chart(1), &a).unwrap();
        // 練習: 等速の周を打った数で重みをつけ、遅い周は入れない
        let mut b = play(200, 1.0, vec![]);
        b.kind = SessionKind::Practice;
        b.laps = vec![
            lap(1.0, 10, 0, Some(0.0)),
            lap(0.7, 10, 0, Some(50.0)),
            lap(1.1, 20, 10, Some(20.0)),
        ];
        r.save(&chart(1), &b).unwrap();
        // ずれの無いセッション（自動演奏だけ）と遅い周だけのセッションは入れない
        let mut c = play(300, 1.0, vec![]);
        c.laps = vec![lap(1.0, 0, 0, None)];
        r.save(&chart(1), &c).unwrap();
        let mut d = play(400, 1.0, vec![]);
        d.laps = vec![lap(0.5, 10, 0, Some(5.0))];
        r.save(&chart(1), &d).unwrap();
        let lags = r.recent_lags(10).unwrap();
        assert_eq!(lags.len(), 2);
        assert_eq!(lags[0].started_at, 200);
        assert_eq!(lags[0].hits, 40);
        assert!((lags[0].mean_ms - 15.0).abs() < 1e-9);
        assert_eq!(lags[1].hits, 30);
        assert_eq!(lags[1].mean_ms, 10.0);
        assert_eq!(lags[1].settings, "{\"input_offset_ms\":3}");
        assert_eq!(lags[1].chart_path, "songs/a/master.dtx");
        assert_eq!(r.recent_lags(1).unwrap().len(), 1);
    }

    #[test]
    fn deleting_a_play_removes_its_notes_but_not_the_time() {
        let mut r = Records::open_in_memory().unwrap();
        let all = "2".repeat(64);
        let best = r
            .save(&chart(1), &scored(100, 900_000, 95.5, &all, true))
            .unwrap();
        let other = r
            .save(&chart(1), &scored(200, 500_000, 60.0, &all, true))
            .unwrap();
        r.add_play_time(time_kind::PLAY, 100, 90_000, Some(best))
            .unwrap();
        let mut practice = play(300, 1.0, vec![]);
        practice.kind = SessionKind::Practice;
        let practice = r.save(&chart(1), &practice).unwrap();
        let rows = |r: &Records, table: &str| -> i64 {
            let sql = format!("SELECT COUNT(*) FROM {table}");
            r.conn.query_row(&sql, [], |row| row.get(0)).unwrap()
        };
        let laps = rows(&r, "laps");
        assert!(r.delete_play(best).unwrap());
        let left: Vec<i64> = r
            .ranking("songs/a/master.dtx", 10)
            .unwrap()
            .iter()
            .map(|e| e.entry.session_id)
            .collect();
        assert_eq!(left, [other]);
        assert_eq!(rows(&r, "laps"), laps - 1);
        assert_eq!(rows(&r, "play_scores"), 1);
        assert_eq!(r.play_times(None).unwrap().len(), 1);
        // もう無い記録と、練習の記録は消さない
        assert!(!r.delete_play(best).unwrap());
        assert!(!r.delete_play(practice).unwrap());
        assert_eq!(rows(&r, "sessions"), 2);
    }

    #[test]
    fn cleared_plays_and_last_played_cover_every_chart() {
        let mut r = Records::open_in_memory().unwrap();
        let all = "2".repeat(64);
        let mut good = scored(100, 900_000, 95.5, &all, true);
        good.laps[0].tally = Tally {
            perfect: 90,
            great: 10,
            max_combo: 100,
            ..Default::default()
        };
        r.save(&chart(1), &good).unwrap();
        r.save(&chart(1), &scored(300, 10_000, 5.0, &all, false))
            .unwrap();
        let other = ChartKey {
            path: "songs/b/basic.dtx",
            ..chart(2)
        };
        let mut practice = play(200, 1.0, vec![]);
        practice.kind = SessionKind::Practice;
        r.save(&other, &practice).unwrap();
        let cleared = r.cleared_plays().unwrap();
        assert_eq!(cleared.len(), 1);
        assert_eq!(cleared[0].chart_path, "songs/a/master.dtx");
        assert_eq!(cleared[0].rate, 95.5);
        assert_eq!(cleared[0].tally.great, 10);
        assert_eq!(cleared[0].tally.max_combo, 100);
        let mut last = r.last_played().unwrap();
        last.sort();
        assert_eq!(
            last,
            vec![
                ("songs/a/master.dtx".to_owned(), 300),
                ("songs/b/basic.dtx".to_owned(), 200)
            ]
        );
    }

    #[test]
    fn progress_length_counts_reached_sections() {
        assert_eq!(PlayScore::reached(&"0".repeat(64)), 0);
        assert_eq!(
            PlayScore::reached(&format!("{}{}", "13".repeat(5), "0".repeat(54))),
            10
        );
        assert_eq!(PlayScore::reached("2222"), 0);
    }

    #[test]
    fn version_1_files_are_upgraded() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(MIGRATIONS[0]).unwrap();
        conn.pragma_update(None, "user_version", 1).unwrap();
        conn.execute_batch(
            "INSERT INTO charts VALUES (1, 'a.dtx', 'A', '', '00', 0);
             INSERT INTO sessions VALUES (1, 1, 'play', 0, '00', '{}');
             INSERT INTO laps VALUES (1, 1, 0, 1.0, 1, NULL, 0, 0, 0, 0, 0, 0, 0, NULL, NULL);
             INSERT INTO hits VALUES (1, 0, 0, 1, 'SD', 'PERFECT', 1.0, 100, NULL, NULL);",
        )
        .unwrap();
        let r = Records::init(conn).unwrap();
        assert_eq!(r.schema_version().unwrap(), MIGRATIONS.len());
        // 前の版の音符は拍の位置が無いので、くせには入らない
        assert!(r.recent_timed_hits(10).unwrap().is_empty());
        assert_eq!(r.recent_results("a.dtx", 10, 10, None).unwrap().len(), 1);
    }

    #[test]
    fn backup_copies_without_upgrading() {
        let dir = std::env::temp_dir().join(format!("st-records-backup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("records.sqlite");
        {
            // 前の版の形のまま（開いたまま、書きかけの分が WAL に残っていても写せる）
            let conn = Connection::open(&src).unwrap();
            conn.pragma_update(None, "journal_mode", "WAL").unwrap();
            conn.execute_batch(MIGRATIONS[0]).unwrap();
            conn.pragma_update(None, "user_version", 1).unwrap();
            conn.execute(
                "INSERT INTO charts VALUES (1, 'a.dtx', 'A', '', '00', 0)",
                [],
            )
            .unwrap();
            let dest = dir.join("copy.sqlite");
            backup_file(&src, &dest).unwrap();
            // 同じ所へもう一度は写さない
            assert!(backup_file(&src, &dest).is_err());
            let copy = Connection::open(&dest).unwrap();
            let v: i64 = copy
                .pragma_query_value(None, "user_version", |row| row.get(0))
                .unwrap();
            assert_eq!(v, 1);
            let n: i64 = copy
                .query_row("SELECT count(*) FROM charts", [], |row| row.get(0))
                .unwrap();
            assert_eq!(n, 1);
        }
        let v: i64 = Connection::open(&src)
            .unwrap()
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(v, 1, "写すときに元の形を書き換えない");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
