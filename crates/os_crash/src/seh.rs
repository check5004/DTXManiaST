//! Windows の構造化例外を、最後に受けるところ。
//!
//! 呼ばれたときにはヒープが壊れているかもしれないので、受けたあとはメモリーを確保せず、前もって用意したものだけを使う。

#![allow(unsafe_code)]

use std::fmt::{self, Write as _};
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use windows::Win32::Foundation::{CloseHandle, HMODULE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_APPEND_DATA, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, OPEN_ALWAYS, WriteFile,
};
use windows::Win32::System::Diagnostics::Debug::{
    EXCEPTION_CONTINUE_SEARCH, EXCEPTION_POINTERS, EXCEPTION_RECORD, SetUnhandledExceptionFilter,
};
use windows::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
    GetModuleFileNameW, GetModuleHandleExW,
};
use windows::core::PCWSTR;

struct Target {
    /// 書くファイル（最後に 0 を付けた UTF-16）
    path: Vec<u16>,
    header: Vec<u8>,
}

static TARGET: OnceLock<Target> = OnceLock::new();
/// もう書いた（書いている途中でまた例外が起きても、繰り返さない）
static WRITTEN: AtomicBool = AtomicBool::new(false);

pub fn install(file: &Path, header: &str) {
    let mut path: Vec<u16> = file.as_os_str().encode_wide().collect();
    path.push(0);
    let target = Target {
        path,
        header: header.as_bytes().to_vec(),
    };
    if TARGET.set(target).is_ok() {
        // SAFETY: 登録する関数は、決められた形（引数 1 つ、戻り値 i32）で、アプリが終わるまで無くならない
        unsafe { SetUnhandledExceptionFilter(Some(on_exception)) };
    }
}

/// だれも受けなかった例外の最後に、Windows が呼ぶ
unsafe extern "system" fn on_exception(info: *const EXCEPTION_POINTERS) -> i32 {
    if !WRITTEN.swap(true, Ordering::SeqCst)
        && let Some(target) = TARGET.get()
    {
        let mut line = Line::new();
        // SAFETY: Windows が渡す `info` と、その中の記録は、この関数が戻るまで使える
        let record = unsafe { info.as_ref().and_then(|i| i.ExceptionRecord.as_ref()) };
        if let Some(r) = record {
            describe(r, &mut line);
        }
        let _ = line.write_str("\n");
        write(target, line.bytes());
    }
    // このあとは、いつもどおり Windows に終わらせてもらう
    EXCEPTION_CONTINUE_SEARCH
}

/// 起きたことの 1 行（例: `access violation (0xC0000005) reading 0x10 in foo.dll+0x1A2B`）
fn describe(r: &EXCEPTION_RECORD, line: &mut Line) {
    let code = r.ExceptionCode.0 as u32;
    let _ = write!(line, "{} (0x{code:08X})", name(code));
    // アクセス違反なら、読んだのか書いたのかと、その番地
    if code == ACCESS_VIOLATION && r.NumberParameters >= 2 {
        let how = match r.ExceptionInformation[0] {
            0 => "reading",
            1 => "writing",
            _ => "running",
        };
        let _ = write!(line, " {how} 0x{:X}", r.ExceptionInformation[1]);
    }
    let at = r.ExceptionAddress as usize;
    let mut module = HMODULE::default();
    // SAFETY: FROM_ADDRESS では、文字列の代わりに番地を渡す決まり。番地の中身は読まれない
    let found = unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            PCWSTR(at as *const u16),
            &mut module,
        )
    };
    if found.is_err() {
        let _ = write!(line, " at 0x{at:X}");
        return;
    }
    let mut buf = [0u16; 260];
    // SAFETY: `module` は今見つけた、読み込まれているもの。書き込む先の長さは渡した配列の長さ
    let n = unsafe { GetModuleFileNameW(Some(module), &mut buf) } as usize;
    let path = &buf[..n.min(buf.len())];
    // フォルダにはユーザーの名前が入ることがあるので、ファイルの名前だけ
    let start = path
        .iter()
        .rposition(|&c| c == u16::from(b'\\'))
        .map_or(0, |i| i + 1);
    let _ = line.write_str(" in ");
    for &c in &path[start..] {
        let c = u8::try_from(c).ok().filter(u8::is_ascii_graphic);
        let _ = line.write_char(char::from(c.unwrap_or(b'?')));
    }
    let _ = write!(line, "+0x{:X}", at.wrapping_sub(module.0 as usize));
}

const ACCESS_VIOLATION: u32 = 0xC000_0005;

/// 例外の種類の名前
fn name(code: u32) -> &'static str {
    match code {
        ACCESS_VIOLATION => "access violation",
        0xC000_0006 => "in-page error",
        0xC000_001D => "illegal instruction",
        0xC000_008E => "float divide by zero",
        0xC000_0094 => "integer divide by zero",
        0xC000_00FD => "stack overflow",
        0xC000_0374 => "heap corruption",
        0xE06D_7363 => "C++ exception",
        _ => "exception",
    }
}

fn write(target: &Target, line: &[u8]) {
    // SAFETY: `path` は 0 で終わる UTF-16 で、アプリが終わるまで動かない
    let file = unsafe {
        CreateFileW(
            PCWSTR(target.path.as_ptr()),
            FILE_APPEND_DATA.0,
            FILE_SHARE_READ,
            None,
            OPEN_ALWAYS,
            FILE_ATTRIBUTE_NORMAL,
            None,
        )
    };
    let Ok(file) = file else { return };
    for bytes in [target.header.as_slice(), line] {
        // SAFETY: 開いたばかりのファイルに、長さの分かっているバイト列を書く
        let _ = unsafe { WriteFile(file, Some(bytes), None, None) };
    }
    // SAFETY: 上で開いたもの。このあとは使わない
    let _ = unsafe { CloseHandle(file) };
}

/// メモリーを確保せずに組み立てる 1 行（入りきらない分は捨てる）
struct Line {
    buf: [u8; 512],
    len: usize,
}

impl Line {
    fn new() -> Self {
        Self {
            buf: [0; 512],
            len: 0,
        }
    }

    fn bytes(&self) -> &[u8] {
        &self.buf[..self.len]
    }
}

impl fmt::Write for Line {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let room = self.buf.len() - self.len;
        let part = &s.as_bytes()[..s.len().min(room)];
        self.buf[self.len..self.len + part.len()].copy_from_slice(part);
        self.len += part.len();
        Ok(())
    }
}
