//! The keyboard layouts the user can switch between, and the one the window in front types with.
use crate::util::{id, text};
use windows::Win32::Foundation::*;
use windows::Win32::Globalization::{GetLocaleInfoEx, LCIDToLocaleName, LOCALE_SLOCALIZEDDISPLAYNAME};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardLayout, GetKeyboardLayoutList, HKL};
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout {
    pub id: isize,
    /// Two or three letters, such as `PT`.
    pub code: String,
    /// The language in words, as Windows calls it.
    pub name: String,
}

fn layout(id: isize) -> Layout {
    let mut b = [0u16; 85];
    unsafe { LCIDToLocaleName(id as u32 & 0xffff, Some(&mut b), 0) };
    let tag = text(&b);
    let mut name = [0u16; 128];
    unsafe { GetLocaleInfoEx(&windows::core::HSTRING::from(&tag), LOCALE_SLOCALIZEDDISPLAYNAME, Some(&mut name)) };
    let name = Some(text(&name)).filter(|n| !n.is_empty()).unwrap_or_else(|| tag.clone());
    Layout { id, code: code(&tag), name }
}
fn code(tag: &str) -> String {
    tag.split('-').next().unwrap_or_default().to_uppercase()
}
/// The one after `now`, around the list. From one that is not on it, the first.
fn after(all: &[isize], now: isize) -> Option<isize> {
    let at = all.iter().position(|l| *l == now).map_or(0, |i| i + 1);
    all.get(at % all.len().max(1)).copied().filter(|l| *l != now)
}

fn ids() -> Vec<isize> {
    let mut all = [HKL::default(); 32];
    let n = unsafe { GetKeyboardLayoutList(Some(&mut all)) };
    all.iter().take(n.max(0) as usize).map(|l| l.0 as isize).collect()
}
/// The window that gets the keys, which may be deep inside the one in front, and its layout.
fn target() -> (HWND, isize) {
    unsafe {
        let front = GetForegroundWindow();
        let mut info = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        let _ = GetGUIThreadInfo(GetWindowThreadProcessId(front, None), &mut info);
        let h = if info.hwndFocus.is_invalid() { front } else { info.hwndFocus };
        (h, GetKeyboardLayout(GetWindowThreadProcessId(h, None)).0 as isize)
    }
}

/// All of them, and the one in use. `known`: what was found last time; names are only looked up when something is new.
pub fn look(known: &[Layout]) -> (Vec<Layout>, isize) {
    let ids = ids();
    let same = ids.len() == known.len() && ids.iter().zip(known).all(|(a, b)| *a == b.id);
    (if same { known.to_vec() } else { ids.into_iter().map(layout).collect() }, target().1)
}
/// Let the window in front go on with the next one.
pub fn next() {
    let (h, now) = target();
    if let (Some(to), true) = (after(&ids(), now), id(h) != 0) {
        unsafe {
            let _ = PostMessageW(Some(h), WM_INPUTLANGCHANGEREQUEST, WPARAM(0), LPARAM(to));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn they_take_turns() {
        assert_eq!((after(&[1, 2, 3], 1), after(&[1, 2, 3], 3)), (Some(2), Some(1)));
        assert_eq!(after(&[1, 2], 9), Some(1));
        assert_eq!((after(&[1], 1), after(&[], 1)), (None, None));
        assert_eq!((code("pt-BR"), code("en-US"), code("")), ("PT".into(), "EN".into(), String::new()));
        assert_eq!(layout(0x0409_0409).code, "EN");
    }
}
