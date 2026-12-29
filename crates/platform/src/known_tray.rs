//! The icons Explorer has. Not every program sends its icon again when a new taskbar asks for it, but on Windows 10 the
//! hidden taskbar still has all of them, on two toolbars: next to the clock and behind the arrow. Later versions of
//! Windows have no such toolbars, and nothing is found there.
use crate::util::text;
use std::ffi::c_void;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Controls::{TBSTATE_HIDDEN, TB_BUTTONCOUNT, TB_GETBUTTON};
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Known {
    pub hwnd: isize,
    pub uid: u32,
    pub callback: u32,
    pub version: u32,
    pub hicon: isize,
    pub tip: String,
}

/// What stands behind a button. `None` for one that is not to be seen, and where it looks different than expected.
fn known(button: &[u8; 32], data: &[u8; 32]) -> Option<Known> {
    let u = |at: usize| u32::from_le_bytes(data[at..at + 4].try_into().unwrap());
    let p = |at: usize| i64::from_le_bytes(data[at..at + 8].try_into().unwrap()) as isize;
    let k = Known { hwnd: p(0), uid: u(8), callback: u(12), version: u(20), hicon: p(24), tip: String::new() };
    (button[8] & TBSTATE_HIDDEN as u8 == 0 && k.hwnd != 0 && k.version <= 4).then_some(k)
}

/// Memory of another process, for as long as it is needed.
struct Other {
    process: HANDLE,
    room: *mut c_void,
}
impl Other {
    fn new(pid: u32) -> Option<Other> {
        unsafe {
            let process = OpenProcess(PROCESS_VM_OPERATION | PROCESS_VM_READ, false, pid).ok()?;
            let room = VirtualAllocEx(process, None, 64, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
            let o = Other { process, room };
            (!room.is_null()).then_some(o)
        }
    }
    /// All of it, or nothing.
    fn read<const N: usize>(&self, at: *const c_void) -> Option<[u8; N]> {
        let (mut b, mut got) = ([0u8; N], 0);
        unsafe { ReadProcessMemory(self.process, at, b.as_mut_ptr() as _, N, Some(&mut got)).ok()? };
        (got == N).then_some(b)
    }
    /// A text of unknown length. It may lie at the very end of what can be read, so it is taken in small steps.
    fn text(&self, at: usize) -> String {
        let mut all = vec![];
        // A small number here is not a place but the number of a text in some list.
        while at > 0xffff && all.len() < 128 {
            let Some(b) = self.read::<2>((at + all.len() * 2) as _) else { break };
            match u16::from_le_bytes(b) {
                0 => break,
                c => all.push(c),
            }
        }
        text(&all)
    }
}
impl Drop for Other {
    fn drop(&mut self) {
        unsafe {
            if !self.room.is_null() {
                let _ = VirtualFreeEx(self.process, self.room, 0, MEM_RELEASE);
            }
            let _ = CloseHandle(self.process);
        }
    }
}

fn child(parent: Option<HWND>, class: PCWSTR) -> Option<HWND> {
    unsafe { FindWindowExW(parent, None, class, None) }.ok()
}
fn ask(h: HWND, m: u32, w: usize, l: isize) -> Option<usize> {
    let mut out = 0usize;
    let ok = unsafe { SendMessageTimeoutW(h, m, WPARAM(w), LPARAM(l), SMTO_ABORTIFHUNG, 500, Some(&mut out)) };
    (ok.0 != 0).then_some(out)
}

/// The icon for removing a drive safely, the one of Explorer's own that we have nothing for. Explorer does not send it again
/// when a new taskbar asks.
pub fn removes_drives(class: &str, uid: u32) -> bool {
    class == "SystemTray_Main" && uid == 1226
}

/// `bar`: the first taskbar of Explorer. Its other icons are left out: we have a clock, a network and a volume of our own.
/// Also returns whether these are all there are: Explorer may be too busy to answer.
pub fn list(bar: HWND) -> (Vec<Known>, bool) {
    let explorer = crate::wins::pid(bar);
    let near = child(Some(bar), w!("TrayNotifyWnd")).and_then(|h| child(Some(h), w!("SysPager"))).and_then(|h| child(Some(h), w!("ToolbarWindow32")));
    let behind = child(None, w!("NotifyIconOverflowWindow")).and_then(|h| child(Some(h), w!("ToolbarWindow32")));
    let mut out = vec![];
    let mut all = near.is_some() && behind.is_some();
    for t in [near, behind].into_iter().flatten().filter(|t| crate::wins::pid(*t) == explorer) {
        let (Some(o), Some(n)) = (Other::new(explorer), ask(t, TB_BUTTONCOUNT, 0, 0)) else {
            all = false;
            continue;
        };
        for i in 0..n.min(200) {
            // It says no when there are fewer by now. Without an answer there will be none for the others either.
            match ask(t, TB_GETBUTTON, i, o.room as isize) {
                None => {
                    all = false;
                    break;
                }
                Some(0) => {
                    all = false;
                    continue;
                }
                Some(_) => {}
            }
            let Some(b) = o.read::<32>(o.room) else {
                all = false;
                break;
            };
            let at = |n: usize| usize::from_le_bytes(b[n..n + 8].try_into().unwrap());
            let d = o.read::<32>(at(16) as _);
            all &= d.is_some();
            let Some(k) = d.and_then(|d| known(&b, &d)) else { continue };
            let h = HWND(k.hwnd as _);
            let pid = crate::wins::pid(h);
            if pid != 0 && (pid != explorer || removes_drives(&crate::wins::class(h), k.uid)) {
                // A program without words on its icon goes by its name.
                let tip = Some(o.text(at(24))).filter(|t| !t.trim().is_empty()).or_else(|| crate::util::process_path(pid).map(|p| crate::util::file_stem(&p)));
                out.push(Known { tip: tip.unwrap_or_default(), ..k });
            }
        }
    }
    (out, all)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_button_tells_about_its_icon() {
        let (mut b, mut d) = ([0u8; 32], [0u8; 32]);
        d[0..8].copy_from_slice(&0x1234i64.to_le_bytes());
        for (at, v) in [(8, 7u32), (12, 0x401), (16, 0x40_0000), (20, 4)] {
            d[at..at + 4].copy_from_slice(&v.to_le_bytes());
        }
        d[24..32].copy_from_slice(&0x99i64.to_le_bytes());
        b[8] = 4;
        assert_eq!(known(&b, &d), Some(Known { hwnd: 0x1234, uid: 7, callback: 0x401, version: 4, hicon: 0x99, tip: String::new() }));
        b[8] = 4 | TBSTATE_HIDDEN as u8;
        assert_eq!(known(&b, &d), None);
        (b[8], d[20]) = (4, 77);
        assert_eq!(known(&b, &d), None, "not what it is taken for");
    }
    #[test]
    fn of_explorer_only_the_one_for_drives_is_taken() {
        assert!(removes_drives("SystemTray_Main", 1226));
        assert!(!removes_drives("SystemTray_Main", 1220) && !removes_drives("TrayNotifyWnd", 1226));
    }
    /// By hand, on Windows 10: `cargo test -p smooth-platform known_tray -- --ignored --nocapture`. Changes nothing.
    #[test]
    #[ignore]
    fn show_them() {
        for k in crate::taskbar::explorer_bars().first().map(|b| list(*b).0).unwrap_or_default() {
            let picture = crate::image::from_hicon(HICON(k.hicon as _)).map(|p| (p.w, p.h));
            println!(
                "{} uid {} version {} {:?} tip {}",
                crate::util::process_path(crate::wins::pid(HWND(k.hwnd as _))).map_or("?".into(), |p| crate::util::file_stem(&p)),
                k.uid,
                k.version,
                picture,
                !k.tip.is_empty()
            );
        }
    }
}
