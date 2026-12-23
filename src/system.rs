//! What this PC is and how busy it is, read straight from Windows. None of it leaves the PC.

use crate::core::*;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows_sys::Win32::Foundation::FILETIME;
use windows_sys::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives};
use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes, GetSystemTimes};
use winreg::RegKey;
use winreg::enums::HKEY_LOCAL_MACHINE;

#[derive(Clone, Debug, Default)]
pub struct Drive {
    pub name: String,
    pub free: u64,
    pub total: u64,
}

#[derive(Clone, Debug, Default)]
pub struct Pc {
    pub cpu: String,
    pub gpu: String,
    pub gpu_memory: u64,
    pub windows: String,
}

#[derive(Clone, Debug, Default)]
pub struct Load {
    /// Percent, 0 to 100.
    pub cpu: f32,
    pub memory_used: u64,
    pub memory_total: u64,
    /// GameDock's own share.
    pub my_cpu: f32,
    pub my_memory: u64,
    pub drives: Vec<Drive>,
}

impl Pc {
    pub fn read() -> Pc {
        let machine = RegKey::predef(HKEY_LOCAL_MACHINE);
        let text = |path: &str, name: &str| -> String {
            machine.open_subkey(path).and_then(|k| k.get_value::<String, _>(name)).unwrap_or_default()
        };
        let class = r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}";
        let mut cards: Vec<(u64, String)> = Vec::new();
        if let Ok(key) = machine.open_subkey(class) {
            for sub in key.enum_keys().flatten().filter(|n| n.bytes().all(|b| b.is_ascii_digit())) {
                let Ok(card) = key.open_subkey(&sub) else { continue };
                let name: String = card.get_value("DriverDesc").unwrap_or_default();
                let real = card.get_value::<String, _>("MatchingDeviceId").is_ok_and(|id| id.to_lowercase().starts_with("pci"));
                if real && !name.is_empty() {
                    cards.push((card.get_value::<u64, _>("HardwareInformation.qwMemorySize").unwrap_or(0), name));
                }
            }
        }
        // Laptops have two; games run on the one with more memory.
        let (gpu_memory, gpu) = cards.into_iter().max_by_key(|c| c.0).unwrap_or_default();
        let version = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
        let build = text(version, "CurrentBuildNumber");
        // Windows 11 still calls itself Windows 10 in the registry.
        let mut windows = text(version, "ProductName");
        if build.parse::<u32>().unwrap_or(0) >= 22000 {
            windows = windows.replace("Windows 10", "Windows 11");
        }
        Pc { cpu: short_cpu(&text(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0", "ProcessorNameString")), gpu, gpu_memory, windows }
    }
}

/// "AMD Ryzen 5 5600X 6-Core Processor   " is longer than it needs to be.
fn short_cpu(name: &str) -> String {
    let name = clean_name(&name.replace("(R)", "").replace("(TM)", "").replace(" CPU", ""));
    let name = name.split(" @ ").next().unwrap_or(&name);
    match name.find("-Core Processor") {
        Some(i) => name[..i].rsplit_once(' ').map_or(name, |p| p.0).to_string(),
        None => name.to_string(),
    }
}

pub fn short_gpu(name: &str) -> &str {
    name.trim_start_matches("NVIDIA ").trim_start_matches("GeForce ").trim_start_matches("AMD ")
}

/// Memory is sold in whole sizes, but Windows reports a little less.
pub fn memory_text(bytes: u64) -> String {
    format!("{} GB", (bytes as f64 / 1_073_741_824.0).round())
}

fn ticks(t: &FILETIME) -> u64 {
    ((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64
}

/// (idle, everything, GameDock) processor time so far.
fn times() -> (u64, u64, u64) {
    unsafe {
        let mut t: [FILETIME; 7] = std::mem::zeroed();
        let [idle, kernel, user, made, gone, my_kernel, my_user] = &mut t;
        GetSystemTimes(idle, kernel, user);
        GetProcessTimes(GetCurrentProcess(), made, gone, my_kernel, my_user);
        // Kernel time already includes idle time.
        (ticks(idle), ticks(kernel) + ticks(user), ticks(my_kernel) + ticks(my_user))
    }
}

fn drives() -> Vec<Drive> {
    const FIXED: u32 = 3;
    let mask = unsafe { GetLogicalDrives() };
    let mut out = Vec::new();
    for i in (0..26).filter(|i| mask & (1 << i) != 0) {
        let name = format!("{}:", (b'A' + i as u8) as char);
        let root: Vec<u16> = format!("{name}\\").encode_utf16().chain([0]).collect();
        let (mut free, mut total) = (0u64, 0u64);
        let ok = unsafe { GetDriveTypeW(root.as_ptr()) == FIXED && GetDiskFreeSpaceExW(root.as_ptr(), &mut free, &mut total, std::ptr::null_mut()) != 0 };
        if ok && total > 0 {
            out.push(Drive { name, free, total });
        }
    }
    out
}

fn share(part: u64, whole: u64) -> f32 {
    if whole == 0 { 0.0 } else { (part as f32 / whole as f32 * 100.0).clamp(0.0, 100.0) }
}

fn measure(before: (u64, u64, u64), after: (u64, u64, u64)) -> Load {
    let all = after.1.saturating_sub(before.1);
    let idle = after.0.saturating_sub(before.0);
    let mut load = Load { cpu: share(all.saturating_sub(idle), all), my_cpu: share(after.2.saturating_sub(before.2), all), drives: drives(), ..Default::default() };
    unsafe {
        let mut m: MEMORYSTATUSEX = std::mem::zeroed();
        m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut m) != 0 {
            (load.memory_total, load.memory_used) = (m.ullTotalPhys, m.ullTotalPhys - m.ullAvailPhys);
        }
        let mut p: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
        if K32GetProcessMemoryInfo(GetCurrentProcess(), &mut p, size_of::<PROCESS_MEMORY_COUNTERS>() as u32) != 0 {
            load.my_memory = p.WorkingSetSize as u64;
        }
    }
    load
}

/// Keeps a fresh reading every two seconds. Ends when nobody holds the result any more.
pub fn watch() -> Arc<Mutex<Load>> {
    let load = Arc::new(Mutex::new(measure((0, 0, 0), (0, 0, 0))));
    let weak = Arc::downgrade(&load);
    std::thread::spawn(move || {
        let mut before = times();
        loop {
            std::thread::sleep(Duration::from_secs(2));
            let after = times();
            let fresh = measure(before, after);
            before = after;
            let Some(load) = weak.upgrade() else { return };
            *load.lock().unwrap_or_else(|e| e.into_inner()) = fresh;
        }
    });
    load
}

/// Handy programs for the sidebar: name, program, arguments. Only ones that are installed.
pub fn utilities() -> Vec<(&'static str, PathBuf, &'static str)> {
    let windows = env_path("SystemRoot").join("System32");
    let list = [
        ("OBS Studio", env_path("ProgramFiles").join(r"obs-studio\bin\64bit\obs64.exe"), ""),
        ("Discord", env_path("LOCALAPPDATA").join(r"Discord\Update.exe"), "--processStart Discord.exe"),
        ("Task Manager", windows.join("Taskmgr.exe"), ""),
    ];
    list.into_iter().filter(|(_, p, _)| p.is_file()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_shortened() {
        assert_eq!(short_cpu("AMD Ryzen 5 5600X 6-Core Processor             "), "AMD Ryzen 5 5600X");
        assert_eq!(short_cpu("Intel(R) Core(TM) i7-9700K CPU @ 3.60GHz"), "Intel Core i7-9700K");
        assert_eq!(short_gpu("NVIDIA GeForce RTX 2060"), "RTX 2060");
        assert_eq!(memory_text(17_095_000_000), "16 GB");
    }

    #[test]
    fn readings_make_sense() {
        let before = times();
        std::thread::sleep(Duration::from_millis(300));
        let l = measure(before, times());
        assert!((0.0..=100.0).contains(&l.cpu) && l.my_cpu <= 100.0, "{l:?}");
        assert!(l.memory_used > 0 && l.memory_used < l.memory_total && l.my_memory > 0, "{l:?}");
        assert!(l.drives.iter().any(|d| d.name == "C:" && d.free < d.total), "{l:?}");
        println!("{:?} {l:?}", Pc::read());
        assert!(!Pc::read().cpu.is_empty());
    }
}
