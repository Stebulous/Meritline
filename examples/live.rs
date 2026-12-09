//! Live check outside the game: a stand-in "game" window, then updates fed in as the game would.
//! Run with VICTORY_ACH_DIR set to a scratch folder.
use achievements::win::*;
use std::time::Duration;

unsafe extern "system" fn proc_(h: HANDLE, m: u32, w: usize, l: isize) -> isize {
    DefWindowProcW(h, m, w, l)
}

fn main() {
    let class = wide("FakeGame");
    unsafe {
        let wc = WNDCLASSW { style: 0, wndproc: proc_, cls_extra: 0, wnd_extra: 0, instance: GetModuleHandleW(std::ptr::null()),
            icon: std::ptr::null_mut(), cursor: std::ptr::null_mut(), background: 6usize as HANDLE, menu_name: std::ptr::null(), class_name: class.as_ptr() };
        RegisterClassW(&wc);
        // WS_OVERLAPPEDWINDOW | WS_VISIBLE
        let h = CreateWindowExW(0, class.as_ptr(), class.as_ptr(), 0x00CF_0000 | 0x1000_0000, 100, 60, 1600, 900,
            std::ptr::null_mut(), std::ptr::null_mut(), GetModuleHandleW(std::ptr::null()), std::ptr::null_mut());
        assert!(!h.is_null());
    }
    achievements::runtime::start();
    let pump = |ms: u64| {
        let end = std::time::Instant::now() + Duration::from_millis(ms);
        while std::time::Instant::now() < end {
            unsafe {
                let mut m: MSG = std::mem::zeroed();
                while PeekMessageW(&mut m, std::ptr::null_mut(), 0, 0, 1) != 0 {
                    TranslateMessage(&m);
                    DispatchMessageW(&m);
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    let steps: Vec<(u64, u32, u32)> = std::env::args().skip(1).map(|a| {
        let v: Vec<u64> = a.split(':').map(|x| x.parse().unwrap()).collect();
        (v[0], v[1] as u32, v[2] as u32)
    }).collect();
    for (wait, id, pct) in steps {
        pump(wait);
        achievements::runtime::inject(id, pct);
    }
    pump(9000);
}
