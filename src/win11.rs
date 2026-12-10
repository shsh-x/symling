use std::ffi::c_void;
use std::mem::size_of;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DwmExtendFrameIntoClientArea, DwmGetColorizationColor, DwmIsCompositionEnabled,
    DwmSetWindowAttribute, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE,
};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Controls::MARGINS;
use windows_sys::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    TrackMouseEvent, TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, CallWindowProcW, GetParent, GetWindow, GetWindowLongPtrW, GetWindowRect,
    GetWindowTextW, IsZoomed, SetWindowLongPtrW, SetWindowPos, SetWindowsHookExW,
    UnhookWindowsHookEx, CBT_CREATEWNDW, GWLP_WNDPROC, GW_OWNER, HCBT_ACTIVATE, HCBT_CREATEWND,
    HHOOK, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCLIENT, HTCLOSE, HTLEFT, HTMAXBUTTON,
    HTMINBUTTON, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT, NCCALCSIZE_PARAMS, SIZE_MAXIMIZED,
    SIZE_RESTORED, SM_CXPADDEDBORDER, SM_CXSIZEFRAME, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SWP_NOZORDER, WA_INACTIVE, WH_CBT, WM_ACTIVATE, WM_CANCELMODE, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_NCACTIVATE, WM_NCCALCSIZE, WM_NCHITTEST, WM_NCLBUTTONDOWN, WM_NCLBUTTONUP,
    WM_NCMOUSELEAVE, WM_NCMOUSEMOVE, WM_SIZE, WS_CHILD,
};

const DWMSBT_MAINWINDOW: i32 = 2; // Mica
const DWMWCP_ROUND: i32 = 2; // Rounded corners
const WINDOW_TITLE: &str = "Symling";
const TITLEBAR_HEIGHT: f32 = 36.0;
const CAPTION_BUTTON_WIDTH: f32 = 46.0;

pub struct Win11Callbacks {
    pub on_active: Box<dyn Fn(bool) + Send + Sync>,
    pub on_maximized: Box<dyn Fn(bool) + Send + Sync>,
    pub on_hover: Box<dyn Fn(bool, bool, bool) + Send + Sync>,
    pub on_pressed: Box<dyn Fn(bool, bool, bool) + Send + Sync>,
    pub on_minimize: Box<dyn Fn() + Send + Sync>,
    pub on_toggle_maximize: Box<dyn Fn() + Send + Sync>,
    pub on_close: Box<dyn Fn() + Send + Sync>,
}

static ORIG_WNDPROC: AtomicIsize = AtomicIsize::new(0);
static HOOK_HANDLE: AtomicIsize = AtomicIsize::new(0);
static TARGET_HWND: AtomicIsize = AtomicIsize::new(0);
static APPLIED: AtomicBool = AtomicBool::new(false);
static IS_DARK: AtomicBool = AtomicBool::new(false);
static PRESSED_HIT: AtomicUsize = AtomicUsize::new(0);
static CALLBACKS: OnceLock<Mutex<Option<Win11Callbacks>>> = OnceLock::new();

fn with_callbacks(f: impl FnOnce(&Win11Callbacks)) {
    if let Some(lock) = CALLBACKS.get() {
        if let Ok(guard) = lock.lock() {
            if let Some(cb) = guard.as_ref() {
                f(cb);
            }
        }
    }
}

unsafe fn call_orig(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let orig = ORIG_WNDPROC.load(Ordering::Relaxed);
    if orig != 0 {
        CallWindowProcW(
            Some(std::mem::transmute::<
                isize,
                unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT,
            >(orig)),
            hwnd,
            msg,
            wparam,
            lparam,
        )
    } else {
        0
    }
}

unsafe fn get_resize_border_width(hwnd: HWND) -> i32 {
    let dpi = GetDpiForWindow(hwnd);
    if dpi != 0 {
        GetSystemMetricsForDpi(SM_CXSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi)
    } else {
        8
    }
}

fn is_caption_hit(hit: usize) -> bool {
    hit == HTMINBUTTON as usize || hit == HTMAXBUTTON as usize || hit == HTCLOSE as usize
}

unsafe extern "system" fn wndproc_hook(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ACTIVATE => {
            let is_active = (wparam & 0xFFFF) as u32 != WA_INACTIVE;
            with_callbacks(|cb| {
                (cb.on_active)(is_active);
                if !is_active {
                    (cb.on_hover)(false, false, false);
                    (cb.on_pressed)(false, false, false);
                }
            });
            call_orig(hwnd, msg, wparam, lparam)
        }
        WM_NCACTIVATE => {
            let mut enabled: BOOL = 0;
            if DwmIsCompositionEnabled(&mut enabled) == 0 && enabled != 0 {
                call_orig(hwnd, msg, wparam, lparam)
            } else {
                1
            }
        }
        WM_SIZE => {
            let is_maximized = match wparam as u32 {
                SIZE_MAXIMIZED => Some(true),
                SIZE_RESTORED => Some(false),
                _ => None,
            };
            if let Some(is_max) = is_maximized {
                with_callbacks(|cb| (cb.on_maximized)(is_max));
            }
            call_orig(hwnd, msg, wparam, lparam)
        }
        WM_NCCALCSIZE if wparam != 0 => {
            if IsZoomed(hwnd) != 0 {
                let params = &mut *(lparam as *mut NCCALCSIZE_PARAMS);
                let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
                let mut mi = MONITORINFO {
                    cbSize: size_of::<MONITORINFO>() as u32,
                    rcMonitor: RECT {
                        left: 0,
                        top: 0,
                        right: 0,
                        bottom: 0,
                    },
                    rcWork: RECT {
                        left: 0,
                        top: 0,
                        right: 0,
                        bottom: 0,
                    },
                    dwFlags: 0,
                };
                if GetMonitorInfoW(monitor, &mut mi) != 0 {
                    params.rgrc[0] = mi.rcWork;
                }
            }
            0
        }
        WM_NCHITTEST => {
            let x = (lparam & 0xFFFF) as i16 as i32;
            let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;

            let mut rect = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            if GetWindowRect(hwnd, &mut rect) == 0 {
                return call_orig(hwnd, msg, wparam, lparam);
            }

            let is_zoomed = IsZoomed(hwnd) != 0;
            if is_zoomed {
                let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
                let mut mi = MONITORINFO {
                    cbSize: size_of::<MONITORINFO>() as u32,
                    rcMonitor: RECT {
                        left: 0,
                        top: 0,
                        right: 0,
                        bottom: 0,
                    },
                    rcWork: RECT {
                        left: 0,
                        top: 0,
                        right: 0,
                        bottom: 0,
                    },
                    dwFlags: 0,
                };
                if GetMonitorInfoW(monitor, &mut mi) != 0 {
                    rect = mi.rcWork;
                }
            }

            // 1. Caption buttons (enables native Win11 Snap Layouts and tooltips)
            let dpi = GetDpiForWindow(hwnd);
            let scale = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
            let title_h = (TITLEBAR_HEIGHT * scale) as i32;
            let btn_w = (CAPTION_BUTTON_WIDTH * scale) as i32;

            if y >= rect.top && y < rect.top + title_h {
                let close_left = rect.right - btn_w;
                if x >= close_left && x < rect.right {
                    return HTCLOSE as LRESULT;
                }
                let max_left = close_left - btn_w;
                if x >= max_left && x < close_left {
                    return HTMAXBUTTON as LRESULT;
                }
                let min_left = max_left - btn_w;
                if x >= min_left && x < max_left {
                    return HTMINBUTTON as LRESULT;
                }
            }

            // 2. Resize borders when not maximized
            if !is_zoomed {
                let border = get_resize_border_width(hwnd);
                let on_left = x - rect.left < border;
                let on_right = rect.right - x <= border;
                let on_top = y - rect.top < border;
                let on_bottom = rect.bottom - y <= border;

                if on_top && on_left {
                    return HTTOPLEFT as LRESULT;
                }
                if on_top && on_right {
                    return HTTOPRIGHT as LRESULT;
                }
                if on_bottom && on_left {
                    return HTBOTTOMLEFT as LRESULT;
                }
                if on_bottom && on_right {
                    return HTBOTTOMRIGHT as LRESULT;
                }
                if on_left {
                    return HTLEFT as LRESULT;
                }
                if on_right {
                    return HTRIGHT as LRESULT;
                }
                if on_top {
                    return HTTOP as LRESULT;
                }
                if on_bottom {
                    return HTBOTTOM as LRESULT;
                }
            }

            // 3. Client area
            HTCLIENT as LRESULT
        }
        WM_NCMOUSEMOVE => {
            let hit = wparam;
            let pressed = PRESSED_HIT.load(Ordering::Relaxed);
            with_callbacks(|cb| {
                if pressed != 0 {
                    if hit == pressed {
                        (cb.on_pressed)(
                            pressed == HTMINBUTTON as usize,
                            pressed == HTMAXBUTTON as usize,
                            pressed == HTCLOSE as usize,
                        );
                    } else {
                        (cb.on_pressed)(false, false, false);
                    }
                    (cb.on_hover)(false, false, false);
                } else {
                    (cb.on_hover)(
                        hit == HTMINBUTTON as usize,
                        hit == HTMAXBUTTON as usize,
                        hit == HTCLOSE as usize,
                    );
                    (cb.on_pressed)(false, false, false);
                }
            });

            let mut tme = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_NONCLIENT | TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            TrackMouseEvent(&mut tme);

            call_orig(hwnd, msg, wparam, lparam)
        }
        WM_NCMOUSELEAVE | WM_MOUSEMOVE => {
            with_callbacks(|cb| {
                (cb.on_hover)(false, false, false);
                (cb.on_pressed)(false, false, false);
            });
            call_orig(hwnd, msg, wparam, lparam)
        }
        WM_NCLBUTTONDOWN if is_caption_hit(wparam) => {
            let hit = wparam;
            PRESSED_HIT.store(hit, Ordering::Relaxed);
            with_callbacks(|cb| {
                (cb.on_pressed)(
                    hit == HTMINBUTTON as usize,
                    hit == HTMAXBUTTON as usize,
                    hit == HTCLOSE as usize,
                );
                (cb.on_hover)(false, false, false);
            });
            0
        }
        WM_NCLBUTTONUP | WM_LBUTTONUP => {
            let hit = wparam;
            let pressed = PRESSED_HIT.swap(0, Ordering::Relaxed);
            with_callbacks(|cb| {
                (cb.on_pressed)(false, false, false);
                (cb.on_hover)(
                    hit == HTMINBUTTON as usize,
                    hit == HTMAXBUTTON as usize,
                    hit == HTCLOSE as usize,
                );

                if pressed != 0 && pressed == hit {
                    if hit == HTMINBUTTON as usize {
                        (cb.on_minimize)();
                    } else if hit == HTMAXBUTTON as usize {
                        (cb.on_toggle_maximize)();
                    } else if hit == HTCLOSE as usize {
                        (cb.on_close)();
                    }
                }
            });

            if is_caption_hit(hit) {
                0
            } else {
                call_orig(hwnd, msg, wparam, lparam)
            }
        }
        WM_CANCELMODE => {
            PRESSED_HIT.store(0, Ordering::Relaxed);
            with_callbacks(|cb| {
                (cb.on_hover)(false, false, false);
                (cb.on_pressed)(false, false, false);
            });
            call_orig(hwnd, msg, wparam, lparam)
        }
        _ => call_orig(hwnd, msg, wparam, lparam),
    }
}

unsafe fn apply_to_hwnd(hwnd: HWND, is_dark: bool) {
    if ORIG_WNDPROC.load(Ordering::Relaxed) == 0 {
        let prev = GetWindowLongPtrW(hwnd, GWLP_WNDPROC);
        if prev != 0 {
            ORIG_WNDPROC.store(prev, Ordering::Relaxed);
            SetWindowLongPtrW(hwnd, GWLP_WNDPROC, wndproc_hook as *const () as isize);
        }
    }

    // 1px bottom margin triggers DWM drop shadow without extending the top frame (avoids phantom DWM caption buttons)
    let margins = MARGINS {
        cxLeftWidth: 0,
        cxRightWidth: 0,
        cyTopHeight: 0,
        cyBottomHeight: 1,
    };
    DwmExtendFrameIntoClientArea(hwnd, &margins);

    let dark_val: i32 = if is_dark { 1 } else { 0 };
    DwmSetWindowAttribute(
        hwnd,
        DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
        &dark_val as *const i32 as *const c_void,
        size_of::<i32>() as u32,
    );

    DwmSetWindowAttribute(
        hwnd,
        DWMWA_WINDOW_CORNER_PREFERENCE as u32,
        &DWMWCP_ROUND as *const i32 as *const c_void,
        size_of::<i32>() as u32,
    );

    DwmSetWindowAttribute(
        hwnd,
        DWMWA_SYSTEMBACKDROP_TYPE as u32,
        &DWMSBT_MAINWINDOW as *const i32 as *const c_void,
        size_of::<i32>() as u32,
    );

    // Force DWM/Windows to recalculate non-client area via our WM_NCCALCSIZE handler
    SetWindowPos(
        hwnd,
        std::ptr::null_mut(),
        0,
        0,
        0,
        0,
        SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED | SWP_NOACTIVATE,
    );

    // Sync initial maximized state
    let is_zoomed = IsZoomed(hwnd) != 0;
    with_callbacks(|cb| (cb.on_maximized)(is_zoomed));
}

unsafe extern "system" fn cbt_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code < 0 {
        return CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam);
    }

    match code as u32 {
        HCBT_CREATEWND => {
            let hwnd = wparam as HWND;
            let cs = &*(*(lparam as *const CBT_CREATEWNDW)).lpcs;
            let is_child = (cs.style as u32 & WS_CHILD) != 0;
            let is_top = !is_child && GetParent(hwnd).is_null() && GetWindow(hwnd, GW_OWNER).is_null();
            if is_top && !cs.lpszName.is_null() {
                let mut len = 0;
                while *cs.lpszName.add(len) != 0 {
                    len += 1;
                }
                let name = String::from_utf16_lossy(std::slice::from_raw_parts(cs.lpszName, len));
                if name == WINDOW_TITLE {
                    TARGET_HWND.store(hwnd as isize, Ordering::Relaxed);
                }
            }
        }
        HCBT_ACTIVATE => {
            let hwnd = wparam as HWND;
            let target = TARGET_HWND.load(Ordering::Relaxed);
            let matches = if target != 0 {
                hwnd as isize == target
            } else {
                let mut buf = [0u16; 64];
                let len = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
                len > 0 && String::from_utf16_lossy(&buf[..len as usize]) == WINDOW_TITLE
            };

            if matches && !APPLIED.swap(true, Ordering::Relaxed) {
                apply_to_hwnd(hwnd, IS_DARK.load(Ordering::Relaxed));
                let hook = HOOK_HANDLE.swap(0, Ordering::Relaxed) as HHOOK;
                if !hook.is_null() {
                    UnhookWindowsHookEx(hook);
                }
            }
        }
        _ => {}
    }

    let hook = HOOK_HANDLE.load(Ordering::Relaxed) as HHOOK;
    CallNextHookEx(hook, code, wparam, lparam)
}

pub struct CbtHookGuard;

impl CbtHookGuard {
    pub fn install(is_dark: bool, callbacks: Win11Callbacks) -> Self {
        IS_DARK.store(is_dark, Ordering::Relaxed);
        APPLIED.store(false, Ordering::Relaxed);
        TARGET_HWND.store(0, Ordering::Relaxed);
        let lock = CALLBACKS.get_or_init(|| Mutex::new(None));
        if let Ok(mut guard) = lock.lock() {
            *guard = Some(callbacks);
        }
        unsafe {
            let tid = GetCurrentThreadId();
            let hook = SetWindowsHookExW(WH_CBT, Some(cbt_proc), std::ptr::null_mut(), tid);
            HOOK_HANDLE.store(hook as isize, Ordering::Relaxed);
        }
        Self
    }
}

impl Drop for CbtHookGuard {
    fn drop(&mut self) {
        let hook = HOOK_HANDLE.swap(0, Ordering::Relaxed) as HHOOK;
        if !hook.is_null() {
            unsafe {
                UnhookWindowsHookEx(hook);
            }
        }
    }
}

/// Reads the current Windows DWM colorization/accent color as `(r, g, b)`.
pub fn get_system_accent_rgb() -> Option<(u8, u8, u8)> {
    let mut colorization: u32 = 0;
    let mut opaque_blend: BOOL = 0;
    let hr = unsafe { DwmGetColorizationColor(&mut colorization, &mut opaque_blend) };
    if hr >= 0 {
        let r = ((colorization >> 16) & 0xFF) as u8;
        let g = ((colorization >> 8) & 0xFF) as u8;
        let b = (colorization & 0xFF) as u8;
        Some((r, g, b))
    } else {
        None
    }
}
