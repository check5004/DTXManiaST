//! 電子ドラムの音源（Roland V71・V51・V31。[`drum_module::vseries`]）と MIDI でやり取りする。
//!
//! - 音源を探す（Identity Request に対応している機種として返事をした出力ポート）
//! - 塊ごとに値を読む（RQ1 → DT1）
//! - 値を書く（DT1）。書く前に元の値を書き戻しの記録（設定のフォルダの `module_restore.toml`）に
//!   機種の名前と一緒に残し、残していない所には書かない
//! - 書き戻して読み直す。アプリが途中で落ちたら、次に起動したときに戻す（[`restore_on_start`]）。
//!   書き戻すのは、その記録を残したのと同じ機種にだけ
//!
//! 返事の SysEx は [`crate::midi::subscribe_sysex`] で受ける。ゲームの入力が音源のポートを
//! 開いていなければ、ここで自分でも開く。

use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use drum_module::journal::{Entry, Journal};
use drum_module::roland::{self, Address, BROADCAST, Collector, Identity, SysexAssembler};
use drum_module::vseries::{self, Block, Model};
use midir::{MidiInput, MidiInputConnection, MidiOutput, MidiOutputConnection};

use crate::config::Config;
use crate::midi::{self, SysexIn};
use crate::time::host_us;

/// 同時に 2 つが音源とやり取りしないように（起動したときの書き戻しと測る道具など）
static SESSION: Mutex<()> = Mutex::new(());

/// RQ1 の返事を待つ時間
const REPLY_WAIT: Duration = Duration::from_millis(800);
/// Identity Request の返事を待つ時間（出力ポートごと）
const IDENTITY_WAIT: Duration = Duration::from_millis(500);
/// 書き戻すときの DT1 の間（大きいデータを分けて送るときの決まりに合わせる）
const RESTORE_GAP: Duration = Duration::from_millis(20);

/// 書き戻しの記録のファイルの名前
const JOURNAL_FILE: &str = "module_restore.toml";
/// V51 だけに対応していたころの書き戻しの記録のファイルの名前
const LEGACY_JOURNAL_FILE: &str = "v51_restore.toml";

/// 書き戻しの記録のファイル
pub fn journal_path() -> Option<PathBuf> {
    Some(Config::dir()?.join(JOURNAL_FILE))
}

/// V51 だけに対応していたころの書き戻しの記録のファイル（あれば読み、次に書くときに移す）
fn legacy_journal_path() -> Option<PathBuf> {
    Some(Config::dir()?.join(LEGACY_JOURNAL_FILE))
}

/// 設定のフォルダのこの名前のファイルが、書き戻しの記録か。記録は今つないでいる音源の本当の値なので、
/// バックアップから戻したり、ほかの PC から読み込んだりしない（古い値を音源に書き戻してしまうため）
pub fn is_journal_file(name: &str) -> bool {
    name == JOURNAL_FILE || name == LEGACY_JOURNAL_FILE
}

/// 名前から、対応している音源のポートらしいか（その機種）
pub fn port_model(name: &str) -> Option<Model> {
    vseries::model_named(name)
}

/// 書き戻した結果
#[derive(Debug, Clone, Default)]
pub struct Restored {
    /// 書き戻した所の数
    pub written: usize,
    /// 読み直して元の値と合った所の数
    pub verified: usize,
    /// 合わなかった所（記録に残したまま。次に起動したときにもう一度戻す）
    pub failed: Vec<String>,
}

/// 見つけた音源とのつながり
pub struct ModuleLink {
    out: MidiOutputConnection,
    rx: Receiver<SysexIn>,
    _inputs: Vec<MidiInputConnection<()>>,
    _session: MutexGuard<'static, ()>,
    /// 送っている MIDI 出力ポートの名前
    pub port: String,
    pub identity: Identity,
    /// 返事をした機種
    pub model: Model,
    journal: Journal,
    /// RQ1 を送ってから返事がそろうまで（µs）
    pub round_trips: Vec<i64>,
    /// DT1 で書いた回数（書き戻しを除く）
    pub writes: usize,
}

impl ModuleLink {
    /// 対応している音源を探す。`note` には見つからなかったわけなどを 1 行ずつ渡す
    pub fn find(note: &mut dyn FnMut(String)) -> Result<Self> {
        let session = SESSION.lock().unwrap_or_else(|e| e.into_inner());
        let rx = midi::subscribe_sysex();
        let inputs = open_inputs(note);
        let probe = MidiOutput::new("DTXManiaST")?;
        let mut ports: Vec<(midir::MidiOutputPort, String)> = probe
            .ports()
            .into_iter()
            .map(|p| {
                let name = probe
                    .port_name(&p)
                    .map(|n| midi::display_name(&n))
                    .unwrap_or_default();
                (p, name)
            })
            .collect();
        if ports.is_empty() {
            bail!("no MIDI output ports");
        }
        // 機種の名前のポートから試す
        ports.sort_by_key(|(_, n)| port_model(n).is_none());
        for (port, name) in &ports {
            let out = MidiOutput::new("DTXManiaST")?;
            let mut conn = match out.connect(port, "dtxmaniast-module") {
                Ok(c) => c,
                Err(e) => {
                    note(format!("{name}: {e}"));
                    continue;
                }
            };
            drain(&rx);
            if let Err(e) = conn.send(&roland::identity_request(BROADCAST)) {
                note(format!("{name}: {e}"));
                continue;
            }
            let deadline = Instant::now() + IDENTITY_WAIT;
            while let Some(m) = recv_until(&rx, deadline) {
                let Some(id) = roland::parse_identity_reply(&m.bytes) else {
                    continue;
                };
                let Some(model) = vseries::model(&id) else {
                    note(format!("{name}: {}", roland::hex(&m.bytes)));
                    continue;
                };
                log::info!(
                    "{}: out {name}, reply from {}, device {:02X}",
                    model.name,
                    m.port,
                    id.device
                );
                return Ok(Self {
                    out: conn,
                    rx,
                    _inputs: inputs,
                    _session: session,
                    port: name.clone(),
                    identity: id,
                    model,
                    journal: load_journal(),
                    round_trips: Vec::new(),
                    writes: 0,
                });
            }
        }
        let names: Vec<&str> = ports.iter().map(|(_, n)| n.as_str()).collect();
        bail!(
            "no supported drum module answered (MIDI out: {})",
            names.join(", ")
        )
    }

    fn device(&self) -> u8 {
        self.identity.device
    }

    /// MIDI のメッセージをそのまま送る
    pub fn send(&mut self, bytes: &[u8]) -> Result<()> {
        self.out.send(bytes).map_err(|e| anyhow!("{e}"))
    }

    /// ノートオン（`channel` は 0〜15）
    pub fn note_on(&mut self, channel: u8, note: u8, velocity: u8) -> Result<()> {
        self.send(&[0x90 | (channel & 0x0F), note & 0x7F, velocity.clamp(1, 127)])
    }

    /// 塊を読む
    pub fn read(&mut self, block: Block) -> Result<Vec<u8>> {
        for _ in 0..3 {
            drain(&self.rx);
            let sent = host_us();
            let msg = roland::rq1(self.device(), &vseries::MODEL_ID, block.addr, block.size);
            self.send(&msg)?;
            let mut c = Collector::new(block.addr, block.size);
            let deadline = Instant::now() + REPLY_WAIT;
            while let Some(m) = recv_until(&self.rx, deadline) {
                if let Some(set) = roland::parse_dt1(&m.bytes, &vseries::MODEL_ID)
                    && set.device == self.device()
                    && c.feed(&set)
                {
                    self.round_trips.push(host_us() - sent);
                    return Ok(c.into_bytes());
                }
            }
        }
        bail!(
            "{} did not answer RQ1 {} ({} bytes)",
            self.model.name,
            block.addr.hex(),
            block.size
        )
    }

    /// 書き戻しの記録に残っている所の数
    pub fn pending(&self) -> usize {
        self.journal.count(self.model.name)
    }

    /// 書き戻しの記録に残っている所のうち、わけが `reasons` のどれかのものの数
    pub fn pending_for(&self, reasons: &[&str]) -> usize {
        let model = self.model.name;
        self.journal
            .entries
            .iter()
            .filter(|e| e.model() == model && reasons.contains(&e.reason.as_str()))
            .count()
    }

    /// `block`（読んだ値は `data`）の `offset` から `len` バイトを書き換える前に、元の値を記録に残して
    /// ファイルに書き出す。同じ所を前に残してあれば、そちらのまま
    pub fn remember(
        &mut self,
        block: Block,
        data: &[u8],
        offset: u32,
        len: usize,
        reason: &str,
    ) -> Result<()> {
        let original = data
            .get(offset as usize..offset as usize + len)
            .ok_or_else(|| anyhow!("{} +{offset:X} is outside the block", block.addr.hex()))?;
        let entry = Entry::new(
            self.model.name,
            &self.port,
            self.device(),
            block.at(offset),
            original,
            reason,
            &chrono::Local::now().to_rfc3339(),
        )
        .in_block(block.addr, block.size);
        if self.journal.remember(entry) {
            save_journal(&self.journal)?;
        }
        Ok(())
    }

    /// 値を書く。元の値を記録に残していない所には書かない
    pub fn write(&mut self, addr: Address, data: &[u8]) -> Result<()> {
        if !self
            .journal
            .covers(self.model.name, self.device(), addr, data.len())
        {
            bail!("not writing {} before keeping the original", addr.hex());
        }
        let msg = roland::dt1(self.device(), &vseries::MODEL_ID, addr, data);
        self.send(&msg)?;
        self.writes += 1;
        Ok(())
    }

    /// この機種の記録から書き戻し、読み直して確かめる。合ったものは記録から消す
    /// （ほかの機種の記録は残す）
    pub fn restore(&mut self) -> Result<Restored> {
        self.restore_where(&|_| true)
    }

    /// この機種の記録のうち、わけが `reasons` のどれかのものだけを書き戻す（[`Self::restore`]）
    pub fn restore_for(&mut self, reasons: &[&str]) -> Result<Restored> {
        self.restore_where(&|e| reasons.contains(&e.reason.as_str()))
    }

    fn restore_where(&mut self, pick: &dyn Fn(&Entry) -> bool) -> Result<Restored> {
        let mut out = Restored::default();
        let model = self.model.name;
        let plan: Vec<(Entry, Address, Vec<u8>)> = self
            .journal
            .restore_plan(model)
            .into_iter()
            .filter(|(e, _, _)| pick(e))
            .map(|(e, a, b)| (e.clone(), a, b))
            .collect();
        if plan.is_empty() {
            return Ok(out);
        }
        for (e, addr, bytes) in &plan {
            let msg = roland::dt1(e.device, &vseries::MODEL_ID, *addr, bytes);
            self.send(&msg)?;
            out.written += 1;
            std::thread::sleep(RESTORE_GAP);
        }
        // 書き戻したあとにあるべき値（同じ所が重なっていれば、一番古い記録の値）
        let mut expected: Vec<(u32, u8)> = Vec::new();
        for (_, addr, bytes) in plan.iter().rev() {
            for (i, &b) in bytes.iter().enumerate() {
                let at = addr.to_index() + i as u32;
                if !expected.iter().any(|&(x, _)| x == at) {
                    expected.push((at, b));
                }
            }
        }
        let mut blocks: Vec<(Address, Vec<u8>)> = Vec::new();
        let mut keep = Journal::default();
        for e in &self.journal.entries.clone() {
            if e.model() != model || !pick(e) {
                keep.entries.push(e.clone());
                continue;
            }
            let ok = match e.block() {
                // 確かめる塊が分からないものは、書き戻したところで終わりにする
                None => true,
                Some((baddr, bsize)) => {
                    let data = match blocks.iter().find(|(a, _)| *a == baddr) {
                        Some((_, d)) => Some(d.clone()),
                        None => match self.read(Block {
                            addr: baddr,
                            size: bsize,
                        }) {
                            Ok(d) => {
                                blocks.push((baddr, d.clone()));
                                Some(d)
                            }
                            Err(err) => {
                                log::warn!("{model} restore check: {err:#}");
                                None
                            }
                        },
                    };
                    match (data, e.addr(), e.original_bytes()) {
                        (Some(d), Some(a), Some(b)) => (0..b.len()).all(|i| {
                            let at = a.to_index() + i as u32;
                            let want = expected.iter().find(|&&(x, _)| x == at).map(|&(_, v)| v);
                            let pos = (at - baddr.to_index()) as usize;
                            d.get(pos).copied() == want
                        }),
                        _ => false,
                    }
                }
            };
            if ok {
                out.verified += 1;
            } else {
                out.failed
                    .push(format!("{} ({}) = {}", e.address, e.reason, e.original));
                keep.entries.push(e.clone());
            }
        }
        self.journal = keep;
        save_journal(&self.journal)?;
        Ok(out)
    }
}

/// 記録が残っていれば音源を探して、その機種の記録を書き戻す。記録が無ければ `None`
pub fn restore_pending(note: &mut dyn FnMut(String)) -> Result<Option<Restored>> {
    if load_journal().is_empty() {
        return Ok(None);
    }
    let mut link = ModuleLink::find(note)?;
    Ok(Some(link.restore()?))
}

/// 起動したとき、前に音源を書き換えたまま終わっていたら（落ちたなど）書き戻す。
/// ゲームの MIDI 入力が開くのを少し待ってから、別のスレッドで行う
pub fn restore_on_start() {
    let exists = |p: Option<PathBuf>| p.is_some_and(|p| p.exists());
    if !exists(journal_path()) && !exists(legacy_journal_path()) {
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("module-restore".into())
        .spawn(|| {
            std::thread::sleep(Duration::from_secs(3));
            let mut notes = Vec::new();
            match restore_pending(&mut |s| notes.push(s)) {
                Ok(Some(r)) if r.failed.is_empty() => {
                    log::info!(
                        "drum module: restored {} values left from last time",
                        r.verified
                    );
                }
                Ok(Some(r)) => log::warn!("drum module: could not restore {}", r.failed.join("; ")),
                Ok(None) => {}
                Err(e) => log::warn!(
                    "drum module: values left from last time are not restored yet ({e:#}) {}",
                    notes.join("; ")
                ),
            }
        });
    if let Err(e) = spawned {
        log::warn!("drum module restore thread: {e}");
    }
}

/// 書き戻しの記録を読む（無ければ前の名前のファイル）。読めないファイルは横に除けて（`.broken`）、空として扱う
fn load_journal() -> Journal {
    let Some(path) = [journal_path(), legacy_journal_path()]
        .into_iter()
        .flatten()
        .find(|p| p.exists())
    else {
        return Journal::default();
    };
    let Ok(text) = fs::read_to_string(&path) else {
        return Journal::default();
    };
    match Journal::from_toml(&text) {
        Ok(j) => {
            if j.broken() > 0 {
                log::warn!("{}: {} broken entries", path.display(), j.broken());
            }
            j
        }
        Err(e) => {
            log::warn!("{}: {e}", path.display());
            let _ = fs::rename(&path, path.with_extension("toml.broken"));
            Journal::default()
        }
    }
}

/// 書き戻しの記録を書き出す（空ならファイルを消す）。途中で落ちても壊れないよう、別のファイルに書いてから置き換える。
/// 前の名前のファイルは、中身をこちらに移したので消す
fn save_journal(journal: &Journal) -> Result<()> {
    let path = journal_path().ok_or_else(|| anyhow!("no settings folder"))?;
    if let Some(old) = legacy_journal_path().filter(|p| p.exists()) {
        fs::remove_file(&old).with_context(|| old.display().to_string())?;
    }
    if journal.is_empty() {
        if path.exists() {
            fs::remove_file(&path).with_context(|| path.display().to_string())?;
        }
        return Ok(());
    }
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("toml.tmp");
    {
        let mut f = fs::File::create(&tmp).with_context(|| tmp.display().to_string())?;
        f.write_all(
            "# DTXManiaST が音源（V71・V51・V31）の値を書き換える前の値です。次に起動したときに、同じ機種へ書き戻します。\n\
             # Values the drum module had before DTXManiaST changed them. They are written back to the same model on the next start.\n\n"
                .as_bytes(),
        )?;
        f.write_all(journal.to_toml().as_bytes())?;
        f.sync_all()?;
    }
    fs::rename(&tmp, &path).with_context(|| path.display().to_string())?;
    Ok(())
}

/// 返事を受ける入力を開く。ゲームの入力（[`crate::midi::MidiIn`]）が開いていない、機種の名前のポートだけ。
/// 機種の名前のポートが無ければ、開いていないポートをすべて開く
fn open_inputs(note: &mut dyn FnMut(String)) -> Vec<MidiInputConnection<()>> {
    let Ok(probe) = MidiInput::new("DTXManiaST") else {
        return Vec::new();
    };
    let tapped = midi::tapped_ports();
    let ports: Vec<(String, midir::MidiInputPort)> = probe
        .ports()
        .into_iter()
        .map(|p| {
            let name = probe
                .port_name(&p)
                .map(|n| midi::display_name(&n))
                .unwrap_or_default();
            (name, p)
        })
        .collect();
    let any_named = ports.iter().any(|(n, _)| port_model(n).is_some());
    let mut out = Vec::new();
    for (name, port) in ports {
        if (any_named && port_model(&name).is_none()) || tapped.contains(&name) {
            continue;
        }
        match open_input(&port, name.clone()) {
            Ok(c) => out.push(c),
            Err(e) => note(format!("{name}: {e:#}")),
        }
    }
    out
}

fn open_input(port: &midir::MidiInputPort, name: String) -> Result<MidiInputConnection<()>> {
    let mut input = MidiInput::new("DTXManiaST")?;
    input.ignore(midir::Ignore::TimeAndActiveSense);
    let mut sysex = SysexAssembler::default();
    input
        .connect(
            port,
            "dtxmaniast-module-in",
            move |_, bytes, _| {
                for m in sysex.feed(bytes) {
                    midi::publish_sysex(&name, m);
                }
            },
            (),
        )
        .map_err(|e| anyhow!("{e}"))
}

fn drain(rx: &Receiver<SysexIn>) {
    while rx.try_recv().is_ok() {}
}

/// `deadline` まで 1 つ待つ
fn recv_until(rx: &Receiver<SysexIn>, deadline: Instant) -> Option<SysexIn> {
    let left = deadline.checked_duration_since(Instant::now())?;
    rx.recv_timeout(left).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn module_port_names() {
        assert_eq!(port_model("V51"), Some(vseries::V51));
        assert_eq!(port_model("MIDIIN2 (V51)"), Some(vseries::V51));
        assert_eq!(port_model("2- v71"), Some(vseries::V71));
        assert_eq!(port_model("V31 Generic Mode"), Some(vseries::V31));
        assert_eq!(port_model("Finger Drum Pad"), None);
    }
}
