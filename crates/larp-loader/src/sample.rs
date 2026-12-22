//! Where the processor's time goes, sampled in the process:
//! `LARP_SAMPLE=<start s>,<seconds>[,<every ms>]` (or `LARP_SAMPLE=<seconds>`
//! from the start) starts a thread that, from `start` seconds after launch
//! and for `seconds`, takes every `every` ms (2 unless set) the stack of
//! each thread of the process the system has running, and notes which
//! threads are ready to run and wait for a processor. At the end it prints
//! to stderr (the log) each thread's time running and waiting ready, and the
//! functions the samples were in: `larp.exe`'s by the innermost one
//! (inlined functions included, from its PDB through DbgHelp), by source
//! line, and including callers; and the other modules' (the title's image,
//! the driver, the system) by the first frame of another module under them.
//!
//! A profiler without administrator rights (ETW sampling needs them). Each
//! running thread is suspended for the moment its stack is copied, so the
//! counts say where time goes, not how fast the game runs meanwhile. Off
//! unless set: nothing but the one read of the variable at start.
//!
//! Ported from LumeGX-RDNA1 (https://github.com/gabztoo/LumeGX-RDNA1,
//! d9b9e5e, crates/larp-loader/src/sample.rs), GPL-3.0-or-later. Adapted:
//! DbgHelp is loaded from System32 only when sampling (larp.exe gains no
//! import of it, and an OptiScaler installed as `dbghelp.dll` beside it is
//! not picked up); functions without symbols (the title's image) are named
//! by the start of their unwind entry instead of by address; each thread's
//! ready time is reported; the schedule is checked instead of panicking on
//! a value `Duration` cannot hold.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use windows_sys::Wdk::System::SystemInformation::{NtQuerySystemInformation, SystemProcessInformation};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::Debug::{
    IMAGEHLP_LINEW64, MODLOAD_DATA, RtlLookupFunctionEntry, SYMBOL_INFOW, SYMFLAG_EXPORT, SYMOPT_DEFERRED_LOADS,
    SYMOPT_LOAD_LINES, SYMOPT_UNDNAME,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, MODULEENTRY32W, Module32FirstW, Module32NextW, TH32CS_SNAPMODULE,
};
use windows_sys::Win32::System::LibraryLoader::{
    GetModuleHandleW, GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, GetCurrentThreadId, OpenThread, THREAD_GET_CONTEXT,
    THREAD_QUERY_INFORMATION, THREAD_QUERY_LIMITED_INFORMATION, THREAD_SUSPEND_RESUME,
};

/// The name id of "no frame of larp.exe on the stack".
const NONE: u32 = u32::MAX;

/// When and how often [`sample_on_schedule`] samples.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Schedule {
    start: Duration,
    seconds: Duration,
    every: Duration,
}

/// `LARP_SAMPLE`'s value: `<start s>,<seconds>[,<every ms>]`, or
/// `<seconds>` alone from the start. The window is at least 1 s and at most
/// a day, the start at most a day, the interval 0.5-100 ms. A word that is
/// not a number, or more than three, is an error (no window is guessed).
fn parse_schedule(value: &str) -> Result<Schedule, String> {
    const DAY: f64 = 86_400.0;
    let mut n = Vec::new();
    for word in value.split(',') {
        match word.trim().parse::<f64>() {
            Ok(x) if x.is_finite() => n.push(x),
            _ => return Err(format!("\"{}\" is not a number of seconds", word.trim())),
        }
    }
    let (start, seconds, every) = match n[..] {
        [d] => (0.0, d, 2.0),
        [s, d] => (s, d, 2.0),
        [s, d, e] => (s, d, e),
        _ => return Err("it takes <start s>,<seconds>[,<every ms>]".to_owned()),
    };
    Ok(Schedule {
        start: Duration::from_secs_f64(start.clamp(0.0, DAY)),
        seconds: Duration::from_secs_f64(seconds.clamp(1.0, DAY)),
        every: Duration::from_secs_f64(every.clamp(0.5, 100.0) / 1000.0),
    })
}

/// Reads `LARP_SAMPLE` and, if set, starts the sampling thread.
pub fn sample_on_schedule() {
    let Some(value) = std::env::var_os("LARP_SAMPLE") else {
        return;
    };
    let schedule = match parse_schedule(&value.to_string_lossy()) {
        Ok(s) => s,
        Err(why) => {
            eprintln!("larp: LARP_SAMPLE ignored: {why}");
            return;
        }
    };
    eprintln!(
        "larp: sampling the threads' stacks from {:.1} s on for {:.1} s, every {:.1} ms (LARP_SAMPLE)",
        schedule.start.as_secs_f64(),
        schedule.seconds.as_secs_f64(),
        schedule.every.as_secs_f64() * 1000.0
    );
    let _ = std::thread::Builder::new().name("larp-sample".to_owned()).spawn(move || {
        std::thread::sleep(schedule.start);
        sample(schedule.seconds, schedule.every);
    });
}

/// A module of the process: its range, name and path (NUL-terminated).
struct Module {
    base: u64,
    end: u64,
    name: String,
    path: Vec<u16>,
}

fn modules() -> Vec<Module> {
    let mut out = Vec::new();
    // SAFETY: a snapshot of this process's modules, walked with a sized entry.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPMODULE, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return out;
        }
        let mut entry: MODULEENTRY32W = std::mem::zeroed();
        entry.dwSize = size_of::<MODULEENTRY32W>() as u32;
        let mut more = Module32FirstW(snapshot, &mut entry) != 0;
        while more {
            let len = entry.szModule.iter().position(|&c| c == 0).unwrap_or(entry.szModule.len());
            let plen = entry.szExePath.iter().position(|&c| c == 0).unwrap_or(entry.szExePath.len());
            let base = entry.modBaseAddr as u64;
            out.push(Module {
                base,
                end: base + u64::from(entry.modBaseSize),
                name: String::from_utf16_lossy(&entry.szModule[..len]),
                path: entry.szExePath[..plen].iter().copied().chain([0]).collect(),
            });
            more = Module32NextW(snapshot, &mut entry) != 0;
        }
        CloseHandle(snapshot);
    }
    out.sort_by_key(|m| m.base);
    out
}

fn module_of(modules: &[Module], pc: u64) -> Option<&Module> {
    let i = modules.partition_point(|m| m.base <= pc);
    i.checked_sub(1).map(|i| &modules[i]).filter(|m| pc < m.end)
}

/// The threads of process `pid` (but `me`) the system has running, and
/// those ready to run and waiting for a processor.
#[derive(Debug, Default, PartialEq)]
struct Seen {
    running: Vec<u32>,
    ready: Vec<u32>,
}

/// [`Seen`] from the system's process list (`SystemProcessInformation`):
/// `SYSTEM_PROCESS_INFORMATION` entries (0x100 bytes on x64, the next one
/// `NextEntryOffset` on, the process id at 0x50), each followed by its
/// threads' `SYSTEM_THREAD_INFORMATION` (0x50 bytes each, the thread id at
/// 0x30, the state at 0x44: 1 ready, 2 running).
fn threads_in(buf: &[u8], pid: u32, me: u32) -> Seen {
    const READY: u32 = 1;
    const RUNNING: u32 = 2;
    let read32 = |at: usize| buf.get(at..at + 4).map_or(0, |b| u32::from_le_bytes(b.try_into().unwrap()));
    let read64 = |at: usize| buf.get(at..at + 8).map_or(0, |b| u64::from_le_bytes(b.try_into().unwrap()));
    let mut seen = Seen::default();
    let mut at = 0usize;
    while at + 0x100 <= buf.len() {
        let next = read32(at) as usize;
        if read64(at + 0x50) == u64::from(pid) {
            let threads = read32(at + 4) as usize;
            for t in 0..threads {
                let ti = at + 0x100 + t * 0x50;
                if ti + 0x50 > buf.len() {
                    break;
                }
                let id = read64(ti + 0x30) as u32;
                match read32(ti + 0x44) {
                    RUNNING if id != me => seen.running.push(id),
                    READY => seen.ready.push(id),
                    _ => {}
                }
            }
            return seen;
        }
        if next == 0 {
            break;
        }
        at += next;
    }
    seen
}

/// Asks the system for its process list into `buf` (grown as it asks) and
/// finds this process's threads in it ([`threads_in`]).
fn query_threads(buf: &mut Vec<u8>, pid: u32, me: u32) -> Option<Seen> {
    loop {
        let mut need = 0u32;
        // SAFETY: the system writes at most `buf.len()` bytes.
        let status = unsafe {
            NtQuerySystemInformation(SystemProcessInformation, buf.as_mut_ptr().cast(), buf.len() as u32, &mut need)
        };
        if status == 0 {
            return Some(threads_in(buf, pid, me));
        }
        // STATUS_INFO_LENGTH_MISMATCH: room for what it needs, and more.
        if status as u32 == 0xC000_0004 && buf.len() < 64 << 20 {
            buf.resize((need as usize).max(buf.len() * 2) + (256 << 10), 0);
            continue;
        }
        return None;
    }
}

/// The last two parts of a source file's path, `dir/file.rs`.
fn short_path(file: &str) -> String {
    let mut parts: Vec<&str> = file.rsplit(['\\', '/']).take(2).collect();
    parts.reverse();
    parts.join("/")
}

/// The start of the function `pc` is in, by the unwind entry that covers it
/// (registered for every image, the title's included), if it has one.
fn function_start(pc: u64) -> Option<u64> {
    let mut image = 0u64;
    // SAFETY: looks up the function table entry covering `pc`, if any.
    let entry = unsafe { RtlLookupFunctionEntry(pc, &mut image, std::ptr::null_mut()) };
    // SAFETY: a non-null entry of a loaded image's function table.
    (!entry.is_null()).then(|| image + u64::from(unsafe { (*entry).BeginAddress }))
}

type Bool = i32;
type Wide = *const u16;
type SetOptions = unsafe extern "system" fn(u32) -> u32;
type Initialize = unsafe extern "system" fn(HANDLE, Wide, Bool) -> Bool;
type LoadModule = unsafe extern "system" fn(HANDLE, HANDLE, Wide, Wide, u64, u32, *const MODLOAD_DATA, u32) -> u64;
type FromAddr = unsafe extern "system" fn(HANDLE, u64, *mut u64, *mut SYMBOL_INFOW) -> Bool;
type IncludeInlineTrace = unsafe extern "system" fn(HANDLE, u64) -> u32;
type QueryInlineTrace = unsafe extern "system" fn(HANDLE, u64, u32, u64, u64, *mut u32, *mut u32) -> Bool;
type FromInlineContext = unsafe extern "system" fn(HANDLE, u64, u32, *mut u64, *mut SYMBOL_INFOW) -> Bool;
type LineFromInlineContext = unsafe extern "system" fn(HANDLE, u64, u32, u64, *mut u32, *mut IMAGEHLP_LINEW64) -> Bool;

/// The DbgHelp functions sampling uses, from System32's `dbghelp.dll`,
/// loaded the first time sampling starts.
struct DbgHelp {
    set_options: SetOptions,
    initialize: Initialize,
    load_module: LoadModule,
    from_addr: FromAddr,
    include_inline_trace: IncludeInlineTrace,
    query_inline_trace: QueryInlineTrace,
    from_inline_context: FromInlineContext,
    line_from_inline_context: LineFromInlineContext,
}

impl DbgHelp {
    fn load() -> Option<DbgHelp> {
        let name: Vec<u16> = "dbghelp.dll".encode_utf16().chain([0]).collect();
        // SAFETY: loads a system library by name from System32 alone.
        let module = unsafe { LoadLibraryExW(name.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32) };
        if module.is_null() {
            return None;
        }
        macro_rules! get {
            ($name:literal, $type:ty) => {{
                // SAFETY: `module` is loaded and the name NUL-terminated.
                let f = unsafe { GetProcAddress(module, concat!($name, "\0").as_ptr()) }?;
                // SAFETY: DbgHelp's export of this name has the signature of
                // the field it is put in (dbghelp.h).
                unsafe { std::mem::transmute::<unsafe extern "system" fn() -> isize, $type>(f) }
            }};
        }
        Some(DbgHelp {
            set_options: get!("SymSetOptions", SetOptions),
            initialize: get!("SymInitializeW", Initialize),
            load_module: get!("SymLoadModuleExW", LoadModule),
            from_addr: get!("SymFromAddrW", FromAddr),
            include_inline_trace: get!("SymAddrIncludeInlineTrace", IncludeInlineTrace),
            query_inline_trace: get!("SymQueryInlineTrace", QueryInlineTrace),
            from_inline_context: get!("SymFromInlineContextW", FromInlineContext),
            line_from_inline_context: get!("SymGetLineFromInlineContextW", LineFromInlineContext),
        })
    }
}

/// A `SYMBOL_INFOW` with room for a 512-character name after it.
#[repr(C)]
struct Info {
    info: SYMBOL_INFOW,
    more: [u16; 512],
}

impl Info {
    fn new() -> Info {
        // SAFETY: zeroed is a valid SYMBOL_INFOW and name buffer.
        let mut info: Info = unsafe { std::mem::zeroed() };
        info.info.SizeOfStruct = size_of::<SYMBOL_INFOW>() as u32;
        info.info.MaxNameLen = 512;
        info
    }

    fn name(&self) -> String {
        let len = (self.info.NameLen as usize).min(512);
        // SAFETY: the name runs on from `Name` into `more`.
        String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(self.info.Name.as_ptr(), len) })
    }
}

/// Names by id, each kept once.
#[derive(Default)]
struct Names {
    names: Vec<String>,
    ids: HashMap<String, u32>,
}

impl Names {
    fn id(&mut self, name: String) -> u32 {
        if let Some(&i) = self.ids.get(&name) {
            return i;
        }
        let i = self.names.len() as u32;
        self.ids.insert(name.clone(), i);
        self.names.push(name);
        i
    }

    fn name(&self, id: u32) -> &str {
        if id == NONE { "(no larp.exe frame)" } else { &self.names[id as usize] }
    }
}

/// One stack, by name ids: the innermost `larp.exe` function at the top and
/// its source line, every `larp.exe` function on it (inlined ones
/// included), another module's function at the top with the first frame of
/// another module under it, and the thread's report key.
#[derive(Debug, Default, PartialEq)]
struct Sample {
    own: Option<u32>,
    line: Option<u32>,
    inclusive: Vec<u32>,
    outside: Option<(u32, u32)>,
    no_exe: bool,
    key: u32,
}

/// The names of what a stack's addresses are in, through DbgHelp where it
/// loaded, cached by address.
struct Symbols {
    dbg: Option<DbgHelp>,
    process: HANDLE,
    exe_base: u64,
    exe_end: u64,
    names: Names,
    at: HashMap<u64, (Vec<u32>, Option<u32>)>,
    /// Other modules' symbols loaded (by base), and names by address.
    loaded: Vec<u64>,
    other: HashMap<u64, u32>,
    keys: HashMap<(u32, u32), u32>,
}

impl Symbols {
    fn new(exe_base: u64, exe_end: u64) -> Symbols {
        // SAFETY: the pseudo handle of this process.
        let process = unsafe { GetCurrentProcess() };
        let mut dbg = DbgHelp::load();
        if dbg.is_none() {
            eprintln!("larp: sampling: DbgHelp could not be loaded, functions by address only");
        }
        if let Some(d) = &dbg {
            let exe = std::env::current_exe().ok();
            let wide = |p: &std::path::Path| -> Vec<u16> { p.as_os_str().to_string_lossy().encode_utf16().chain([0]).collect() };
            let path = exe.as_deref().map(wide).unwrap_or_else(|| vec![0]);
            let dir = exe.as_deref().and_then(std::path::Path::parent).map(wide).unwrap_or_else(|| vec![0]);
            // SAFETY: DbgHelp, used by this thread alone, on this process.
            unsafe {
                (d.set_options)(SYMOPT_UNDNAME | SYMOPT_DEFERRED_LOADS | SYMOPT_LOAD_LINES);
                if (d.initialize)(process, dir.as_ptr(), 0) == 0 {
                    eprintln!("larp: sampling: DbgHelp could not start, functions by address only");
                    dbg = None;
                } else if (d.load_module)(
                    process,
                    std::ptr::null_mut(),
                    path.as_ptr(),
                    std::ptr::null(),
                    exe_base,
                    (exe_end - exe_base) as u32,
                    std::ptr::null(),
                    0,
                ) == 0
                {
                    eprintln!("larp: sampling: larp.exe's symbols could not be loaded (larp.pdb beside it?), functions by address only");
                }
            }
        }
        Symbols {
            dbg,
            process,
            exe_base,
            exe_end,
            names: Names::default(),
            at: HashMap::new(),
            loaded: Vec::new(),
            other: HashMap::new(),
            keys: HashMap::new(),
        }
    }

    fn in_exe(&self, pc: u64) -> bool {
        pc >= self.exe_base && pc < self.exe_end
    }

    /// `module!function` at `pc` in a module other than `larp.exe`: its
    /// PDB's symbol where DbgHelp finds one, an export when `pc` is in the
    /// exported function, else `module+rva` of the function's start.
    fn other(&mut self, modules: &[Module], pc: u64) -> u32 {
        if let Some(&i) = self.other.get(&pc) {
            return i;
        }
        let Some(m) = module_of(modules, pc) else {
            return self.names.id("?".to_owned());
        };
        let func = function_start(pc);
        let mut symbol = None;
        if let Some(d) = &self.dbg {
            // SAFETY: DbgHelp on this process; the structures are sized as asked.
            unsafe {
                if !self.loaded.contains(&m.base) {
                    self.loaded.push(m.base);
                    (d.load_module)(
                        self.process,
                        std::ptr::null_mut(),
                        m.path.as_ptr(),
                        std::ptr::null(),
                        m.base,
                        (m.end - m.base) as u32,
                        std::ptr::null(),
                        0,
                    );
                }
                let mut info = Info::new();
                let mut disp = 0u64;
                if (d.from_addr)(self.process, pc, &mut disp, &mut info.info) != 0 && info.info.ModBase == m.base {
                    let export = info.info.Flags & SYMFLAG_EXPORT != 0;
                    if !export || func.is_none_or(|f| f == pc - disp) {
                        symbol = Some(info.name());
                    }
                }
            }
        }
        let name = match (symbol, func) {
            (Some(s), _) => format!("{}!{s}", m.name),
            (None, Some(f)) => format!("{}+{:#x}", m.name, f - m.base),
            (None, None) => format!("{}+{:#x}", m.name, pc - m.base),
        };
        let i = self.names.id(name);
        self.other.insert(pc, i);
        i
    }

    /// `larp.exe`'s functions at `pc`, innermost (inlined) first, and the
    /// innermost one's source line (a return address is looked up one byte
    /// back by the caller).
    fn of(&mut self, pc: u64) -> (Vec<u32>, Option<u32>) {
        if let Some(v) = self.at.get(&pc) {
            return v.clone();
        }
        let mut names = Vec::new();
        let mut line = None;
        if let Some(d) = &self.dbg {
            // SAFETY: DbgHelp on this process; the structures are sized as asked.
            unsafe {
                let mut info = Info::new();
                let mut disp = 0u64;
                let inlined = (d.include_inline_trace)(self.process, pc);
                let mut first_ctx = None;
                if inlined > 0 {
                    let (mut ctx, mut index) = (0u32, 0u32);
                    if (d.query_inline_trace)(self.process, pc, 0, pc, pc, &mut ctx, &mut index) != 0 {
                        for k in 0..inlined {
                            if (d.from_inline_context)(self.process, pc, ctx + k, &mut disp, &mut info.info) != 0 {
                                names.push(info.name());
                                first_ctx.get_or_insert(ctx + k);
                            }
                        }
                    }
                }
                if (d.from_addr)(self.process, pc, &mut disp, &mut info.info) != 0 {
                    names.push(info.name());
                }
                let mut l: IMAGEHLP_LINEW64 = std::mem::zeroed();
                l.SizeOfStruct = size_of::<IMAGEHLP_LINEW64>() as u32;
                let mut ldisp = 0u32;
                if (d.line_from_inline_context)(self.process, pc, first_ctx.unwrap_or(0), 0, &mut ldisp, &mut l) != 0
                    && !l.FileName.is_null()
                {
                    let len = (0..).take_while(|&i| *l.FileName.add(i) != 0).count();
                    let file = String::from_utf16_lossy(std::slice::from_raw_parts(l.FileName, len));
                    line = Some(format!("{}:{}", short_path(&file), l.LineNumber));
                }
            }
        }
        if names.is_empty() {
            let at = function_start(pc).unwrap_or(pc);
            names.push(format!("larp.exe+{:#x}", at - self.exe_base));
        }
        let ids: Vec<u32> = names.into_iter().map(|n| self.names.id(n)).collect();
        let line = line.map(|l| self.names.id(l));
        self.at.insert(pc, (ids.clone(), line));
        (ids, line)
    }

    /// One thread's stack, innermost frame first, by name ids; `modules` is
    /// taken again when the top is in none of them (a module loaded since).
    fn resolve(&mut self, modules: &mut Vec<Module>, frames: &[u64]) -> Sample {
        let mut s = Sample::default();
        let mut first_exe = None;
        for (i, &pc) in frames.iter().enumerate() {
            if !self.in_exe(pc) {
                continue;
            }
            // (a return address: the call is one byte before it)
            let (names, line) = self.of(if i == 0 { pc } else { pc - 1 });
            if i == 0 {
                s.own = Some(names[0]);
                s.line = line;
            }
            first_exe.get_or_insert(names[0]);
            for n in names {
                if !s.inclusive.contains(&n) {
                    s.inclusive.push(n);
                }
            }
        }
        s.no_exe = first_exe.is_none();
        let top = frames[0];
        if self.in_exe(top) {
            s.key = s.own.unwrap_or(NONE);
            return s;
        }
        if module_of(modules, top).is_none() {
            *modules = self::modules();
        }
        // The function at the top, and the first frame of another module
        // under it (who called into it).
        let at = self.other(modules, top);
        let top_module = module_of(modules, top).map(|m| m.base);
        let caller = frames
            .iter()
            .skip(1)
            .find(|&&pc| module_of(modules, pc).map(|m| m.base) != top_module)
            .map(|&pc| if self.in_exe(pc) { self.of(pc - 1).0[0] } else { self.other(modules, pc - 1) });
        s.outside = Some((at, caller.or(first_exe).unwrap_or(NONE)));
        let under = first_exe.unwrap_or(NONE);
        s.key = match self.keys.get(&(at, under)) {
            Some(&k) => k,
            None => {
                let k = match first_exe {
                    Some(f) => format!("{} <- {}", self.names.name(at), self.names.name(f)),
                    None => format!("{} (no larp.exe frame)", self.names.name(at)),
                };
                let k = self.names.id(k);
                self.keys.insert((at, under), k);
                k
            }
        };
        s
    }
}

/// One thread's counts: stacks taken while it ran (by its report key), and
/// rounds it was ready and waiting for a processor.
#[derive(Default)]
struct ThreadTally {
    running: u64,
    ready: u64,
    at: HashMap<u32, u64>,
}

/// What the rounds found, summed.
#[derive(Default)]
struct Tally {
    rounds: u64,
    stacks: u64,
    running_sum: u64,
    ready_sum: u64,
    no_exe: u64,
    own: HashMap<u32, u64>,
    lines: HashMap<u32, u64>,
    inclusive: HashMap<u32, u64>,
    outside: HashMap<(u32, u32), u64>,
    threads: HashMap<u32, ThreadTally>,
}

/// `map`'s `n` largest, by count and then by key (a stable order).
fn ranked<K: Copy + Ord>(map: &HashMap<K, u64>, n: usize) -> Vec<(K, u64)> {
    let mut v: Vec<(K, u64)> = map.iter().map(|(&k, &c)| (k, c)).collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    v.truncate(n);
    v
}

impl Tally {
    /// A round: the threads running and those ready to run.
    fn round(&mut self, seen: &Seen) {
        self.rounds += 1;
        self.running_sum += seen.running.len() as u64;
        self.ready_sum += seen.ready.len() as u64;
        for &id in &seen.ready {
            self.threads.entry(id).or_default().ready += 1;
        }
    }

    /// The stack of thread `id`, which was running.
    fn add(&mut self, id: u32, s: &Sample) {
        self.stacks += 1;
        if s.no_exe {
            self.no_exe += 1;
        }
        if let Some(own) = s.own {
            *self.own.entry(own).or_default() += 1;
        }
        if let Some(line) = s.line {
            *self.lines.entry(line).or_default() += 1;
        }
        for &n in &s.inclusive {
            *self.inclusive.entry(n).or_default() += 1;
        }
        if let Some(o) = s.outside {
            *self.outside.entry(o).or_default() += 1;
        }
        let t = self.threads.entry(id).or_default();
        t.running += 1;
        *t.at.entry(s.key).or_default() += 1;
    }

    /// The report: `secs` the rounds took, thread names by id.
    fn report(&self, names: &Names, thread_names: &HashMap<u32, String>, secs: f64) -> String {
        use std::fmt::Write;
        let pct = |n: u64| 100.0 * n as f64 / self.stacks.max(1) as f64;
        // A round stands for the time until the next one.
        let ms_each = secs * 1000.0 / self.rounds.max(1) as f64;
        let mut out = String::new();
        let _ = writeln!(
            out,
            "larp: sampling (LARP_SAMPLE): {} stacks of threads the system had running, {} rounds in {secs:.1} s ({ms_each:.2} ms each); \
             a round found {:.2} threads running and {:.2} ready (waiting for a processor) on average; {:.1}% of the stacks with no larp.exe frame",
            self.stacks,
            self.rounds,
            self.running_sum as f64 / self.rounds.max(1) as f64,
            self.ready_sum as f64 / self.rounds.max(1) as f64,
            pct(self.no_exe)
        );
        let mut threads: Vec<(&u32, &ThreadTally)> = self.threads.iter().collect();
        threads.sort_by(|a, b| (b.1.running + b.1.ready).cmp(&(a.1.running + a.1.ready)).then(a.0.cmp(b.0)));
        let _ = writeln!(
            out,
            "  threads by time running and waiting ready (about a round each), with where their stacks were (the innermost larp.exe function, or the module at the top):"
        );
        for (id, t) in threads.into_iter().take(24) {
            let parts: Vec<String> = ranked(&t.at, 4)
                .into_iter()
                .map(|(k, n)| format!("{:.0}% {}", 100.0 * n as f64 / t.running.max(1) as f64, names.name(k)))
                .collect();
            let _ = writeln!(
                out,
                "    {:5.1}% thread {id} \"{}\": running {:.0} ms, ready {:.0} ms: {}",
                pct(t.running),
                thread_names.get(id).map_or("", String::as_str),
                t.running as f64 * ms_each,
                t.ready as f64 * ms_each,
                parts.join(" | ")
            );
        }
        let top = |title: &str, map: &HashMap<u32, u64>, n: usize, out: &mut String| {
            let _ = writeln!(out, "  {title}:");
            for (k, c) in ranked(map, n) {
                let _ = writeln!(out, "    {:5.1}% {}", pct(c), names.name(k));
            }
        };
        top("innermost larp.exe function at the top of the stack (self)", &self.own, 60, &mut out);
        top("source line at the top of the stack", &self.lines, 50, &mut out);
        top("larp.exe functions anywhere on the stack (inclusive)", &self.inclusive, 100, &mut out);
        let _ = writeln!(out, "  another module's function at the top, by the first frame of another module under it:");
        for ((m, f), c) in ranked(&self.outside, 40) {
            let _ = writeln!(out, "    {:5.1}% {} <- {}", pct(c), names.name(m), names.name(f));
        }
        out
    }
}

/// The name a thread was given, by id (empty if it has none or is gone).
fn thread_name(id: u32) -> String {
    // SAFETY: opens a thread of this process to read its description.
    let thread = unsafe { OpenThread(THREAD_QUERY_LIMITED_INFORMATION, 0, id) };
    if thread.is_null() {
        return String::new();
    }
    let name = crate::stacks::name_of(thread);
    // SAFETY: we opened it.
    unsafe { CloseHandle(thread) };
    name
}

fn sample(seconds: Duration, every: Duration) {
    // SAFETY: the module handle of the process's own image.
    let exe_base = unsafe { GetModuleHandleW(std::ptr::null()) } as u64;
    let mut mods = modules();
    let exe_end = mods.iter().find(|m| m.base == exe_base).map_or(exe_base, |m| m.end);
    let mut symbols = Symbols::new(exe_base, exe_end);
    let mut tally = Tally::default();
    let mut thread_names: HashMap<u32, String> = HashMap::new();
    let mut buf = vec![0u8; 1 << 20];
    // SAFETY: plain queries.
    let (pid, me) = unsafe { (GetCurrentProcessId(), GetCurrentThreadId()) };
    let start = Instant::now();
    while start.elapsed() < seconds {
        let Some(seen) = query_threads(&mut buf, pid, me) else {
            std::thread::sleep(every);
            continue;
        };
        tally.round(&seen);
        for &id in seen.ready.iter().chain(&seen.running) {
            thread_names.entry(id).or_insert_with(|| thread_name(id));
        }
        for &id in &seen.running {
            // SAFETY: a thread of this process.
            let thread = unsafe { OpenThread(THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT | THREAD_QUERY_INFORMATION, 0, id) };
            if thread.is_null() {
                continue;
            }
            let (frames, _) = crate::stacks::frames_of(thread);
            // SAFETY: we opened it.
            unsafe { CloseHandle(thread) };
            if frames.is_empty() {
                continue;
            }
            let s = symbols.resolve(&mut mods, &frames);
            tally.add(id, &s);
        }
        std::thread::sleep(every);
    }
    eprint!("{}", tally.report(&symbols.names, &thread_names, start.elapsed().as_secs_f64()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schedule_takes_one_two_or_three_numbers() {
        let ms = |m: f64| Duration::from_secs_f64(m / 1000.0);
        assert_eq!(
            parse_schedule("30").unwrap(),
            Schedule { start: Duration::ZERO, seconds: Duration::from_secs(30), every: ms(2.0) }
        );
        assert_eq!(
            parse_schedule(" 600 , 20 ").unwrap(),
            Schedule { start: Duration::from_secs(600), seconds: Duration::from_secs(20), every: ms(2.0) }
        );
        assert_eq!(
            parse_schedule("5,10,1").unwrap(),
            Schedule { start: Duration::from_secs(5), seconds: Duration::from_secs(10), every: ms(1.0) }
        );
    }

    /// Out-of-range values are clamped; words that are not finite numbers
    /// are refused rather than panicking in `Duration::from_secs_f64`.
    #[test]
    fn schedule_clamps_and_refuses() {
        let s = parse_schedule("-5,0.1,1000").unwrap();
        assert_eq!(s.start, Duration::ZERO);
        assert_eq!(s.seconds, Duration::from_secs(1));
        assert_eq!(s.every, Duration::from_millis(100));
        assert_eq!(parse_schedule("1e30,1e30").unwrap().seconds, Duration::from_secs(86_400));
        for bad in ["", "abc", "10,x", "inf", "1,NaN", "1,2,3,4"] {
            assert!(parse_schedule(bad).is_err(), "{bad:?}");
        }
    }

    /// A process list as the system writes it: two processes, the second
    /// ours with a running, a ready, a waiting and the sampler's own thread.
    #[test]
    fn threads_in_reads_the_process_list() {
        let mut buf = vec![0u8; 0x100 + 0x100 + 4 * 0x50];
        let put32 = |buf: &mut Vec<u8>, at: usize, v: u32| buf[at..at + 4].copy_from_slice(&v.to_le_bytes());
        let put64 = |buf: &mut Vec<u8>, at: usize, v: u64| buf[at..at + 8].copy_from_slice(&v.to_le_bytes());
        put32(&mut buf, 0, 0x100);
        put32(&mut buf, 4, 0);
        put64(&mut buf, 0x50, 4);
        let p = 0x100;
        put32(&mut buf, p, 0);
        put32(&mut buf, p + 4, 4);
        put64(&mut buf, p + 0x50, 77);
        for (t, (id, state)) in [(10u64, 2u32), (11, 1), (12, 5), (13, 2)].into_iter().enumerate() {
            let ti = p + 0x100 + t * 0x50;
            put64(&mut buf, ti + 0x30, id);
            put32(&mut buf, ti + 0x44, state);
        }
        assert_eq!(threads_in(&buf, 77, 13), Seen { running: vec![10], ready: vec![11] });
        assert_eq!(threads_in(&buf, 78, 13), Seen::default());
        // A list cut short reads no thread past its end.
        assert_eq!(threads_in(&buf[..p + 0x100 + 0x50], 77, 0), Seen { running: vec![10], ready: vec![] });
    }

    #[test]
    fn short_path_keeps_the_folder_and_file() {
        assert_eq!(short_path(r"D:\larp\crates\larp-gpu\src\draw.rs"), "src/draw.rs");
        assert_eq!(short_path("draw.rs"), "draw.rs");
        assert_eq!(short_path("/a/b/c.rs"), "b/c.rs");
    }

    #[test]
    fn ranked_orders_by_count_then_key() {
        let map: HashMap<u32, u64> = [(3, 5), (1, 5), (2, 9), (4, 1)].into_iter().collect();
        assert_eq!(ranked(&map, 3), vec![(2, 9), (1, 5), (3, 5)]);
    }

    /// The tally sums stacks by function, line and thread, and the report
    /// gives each thread its running and ready time at a round's length.
    #[test]
    fn tally_report_sums_threads_and_functions() {
        let mut names = Names::default();
        let draw = names.id("larp_gpu::draw::State::bind".to_owned());
        let list = names.id("larp_gpu::list::with_state".to_owned());
        let line = names.id("src/draw.rs:3800".to_owned());
        let driver = names.id("amdxc64.dll+0x1000".to_owned());
        let key = names.id("amdxc64.dll+0x1000 <- larp_gpu::list::with_state".to_owned());
        let mut tally = Tally::default();
        for _ in 0..4 {
            tally.round(&Seen { running: vec![7, 8], ready: vec![9] });
            tally.add(
                7,
                &Sample { own: Some(draw), line: Some(line), inclusive: vec![draw, list], outside: None, no_exe: false, key: draw },
            );
            tally.add(
                8,
                &Sample { own: None, line: None, inclusive: vec![list], outside: Some((driver, list)), no_exe: false, key },
            );
        }
        assert_eq!(tally.stacks, 8);
        assert_eq!(tally.inclusive[&list], 8);
        assert_eq!(tally.threads[&9].ready, 4);
        let thread_names: HashMap<u32, String> = [(7, "render".to_owned()), (9, "worker".to_owned())].into_iter().collect();
        let report = tally.report(&names, &thread_names, 0.008);
        assert!(report.contains("8 stacks of threads the system had running, 4 rounds in 0.0 s (2.00 ms each)"), "{report}");
        assert!(report.contains("2.00 threads running and 1.00 ready"), "{report}");
        assert!(report.contains("50.0% thread 7 \"render\": running 8 ms, ready 0 ms: 100% larp_gpu::draw::State::bind"), "{report}");
        assert!(report.contains("0.0% thread 9 \"worker\": running 0 ms, ready 8 ms"), "{report}");
        assert!(report.contains("100.0% larp_gpu::list::with_state\n"), "{report}");
        assert!(report.contains("50.0% src/draw.rs:3800"), "{report}");
        assert!(report.contains("50.0% amdxc64.dll+0x1000 <- larp_gpu::list::with_state"), "{report}");
        assert_eq!(names.name(NONE), "(no larp.exe frame)");
    }
}
