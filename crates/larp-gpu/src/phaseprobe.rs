//! The GPU crate's side of the phase timeline and the hitch flight
//! recorder (\`larp_core::phase\`, \`larp_core::flight\`): the process's
//! counters at each present's end, and the memory figures a hitch's dump
//! ends with. Off (neither \`LARP_PHASE_LOG\` nor \`LARP_FLIGHT_RECORDER\`
//! set), nothing is read.
//!
//! Ported from larp-more-better
//! (https://github.com/larp-more-better/larp-more-better, 5c6340c, the
//! present-end hook in crates/larp-gpu/src/host.rs), GPL-3.0-or-later.
//! Adapted: the process's CPU time, page faults and bytes read are ours.

/// Starts the timeline as the environment asks (\`larp_core::phase::init\`)
/// and gives the flight recorder its memory figures. Call once before the
/// hooks are placed.
pub fn init() {
    larp_core::phase::init();
    if larp_core::phase::on() {
        larp_core::flight::set_dump_extra(memory);
    }
}

/// The title's present has ended: the frame is recorded with the
/// process's counters.
#[inline]
pub(crate) fn present_end() {
    if larp_core::phase::on() {
        larp_core::phase::present_end(process());
    }
}

/// The process's totals so far: draws, CPU time, page faults, bytes read.
fn process() -> larp_core::phase::Process {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessIoCounters, GetProcessTimes, IO_COUNTERS};
    let zero = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
    // SAFETY: our own process and four valid out pointers.
    unsafe { GetProcessTimes(GetCurrentProcess(), &mut created, &mut exited, &mut kernel, &mut user) };
    let micros = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime)) / 10;
    let mut memory = PROCESS_MEMORY_COUNTERS { cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32, ..Default::default() };
    // SAFETY: our own process and a sized structure.
    unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut memory, memory.cb) };
    let mut io = IO_COUNTERS::default();
    // SAFETY: our own process and a valid out pointer.
    unsafe { GetProcessIoCounters(GetCurrentProcess(), &mut io) };
    larp_core::phase::Process {
        draws: crate::draw::drawn(),
        cpu_us: micros(user) + micros(kernel),
        page_faults: u64::from(memory.PageFaultCount),
        read_bytes: io.ReadTransferCount,
    }
}

/// The PC's and the process's memory as a dump is written: the physical
/// memory available, the system's commit and the process's.
fn memory() -> String {
    let available = crate::host::available_physical_ram().map_or_else(|| "unknown".to_owned(), |b| format!("{} MB", b >> 20));
    let commit = match crate::host::system_commit() {
        Some((used, limit)) => format!("{} of {} MB", used >> 20, limit >> 20),
        None => "unknown".to_owned(),
    };
    format!(
        "the PC's physical memory available {available}, system commit {commit}, process commit {} MB",
        crate::host::private_bytes() >> 20
    )
}
