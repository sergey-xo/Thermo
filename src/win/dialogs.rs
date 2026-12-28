//! Modeless dialogs. The existing message loop continues to poll the probe.
use super::*;
use crate::dialog::{Content, Control, Dialog, HEADER, PAWN_URL};
use std::os::windows::ffi::OsStrExt;
use windows_sys::Win32::System::{DataExchange::*, Memory::*, Ole::CF_UNICODETEXT};

const RESIZE: u32 = WM_APP + 17;
const CANCEL: u32 = WM_APP + 18;

unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // Keep state in the outer message loop, including for synchronous notifications.
    match msg {
        WM_CLOSE => {
            PostMessageW(h, DISMISS, 0, 0);
            0
        }
        WM_DPICHANGED | WM_DISPLAYCHANGE | WM_EXITSIZEMOVE => {
            PostMessageW(h, RESIZE, 0, 0);
            0
        }
        WM_CANCELMODE | WM_CAPTURECHANGED | WM_KILLFOCUS => {
            PostMessageW(h, CANCEL, 0, 0);
            DefWindowProcW(h, msg, w, l)
        }
        WM_ERASEBKGND => 1,
        _ => DefWindowProcW(h, msg, w, l),
    }
}

// Suppress shell error boxes and show failures in Thermo.
pub(super) unsafe fn open(hwnd: HWND, target: &std::ffi::OsStr) -> bool {
    let path: Vec<u16> = target.encode_wide().chain([0]).collect();
    let verb = wide("open");
    let mut info: SHELLEXECUTEINFOW = zeroed();
    info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
    info.hwnd = hwnd;
    info.fMask = SEE_MASK_FLAG_NO_UI;
    info.lpVerb = verb.as_ptr();
    info.lpFile = path.as_ptr();
    info.nShow = SW_SHOWNORMAL;
    ShellExecuteExW(&mut info) != 0
}

unsafe fn copy(hwnd: HWND, text: &str) -> bool {
    let data = wide(text);
    let handle = GlobalAlloc(GMEM_MOVEABLE, std::mem::size_of_val(data.as_slice()));
    if handle.is_null() {
        return false;
    }
    let dest = GlobalLock(handle).cast::<u16>();
    if dest.is_null() {
        GlobalFree(handle);
        return false;
    }
    std::ptr::copy_nonoverlapping(data.as_ptr(), dest, data.len());
    GlobalUnlock(handle);
    if OpenClipboard(hwnd) != 0 {
        let ok =
            EmptyClipboard() != 0 && !SetClipboardData(CF_UNICODETEXT.into(), handle).is_null();
        CloseClipboard();
        if ok {
            // The clipboard owns the global handle now.
            return true;
        }
    }
    GlobalFree(handle);
    false
}

pub(super) struct Window {
    pub(super) hwnd: HWND,
    ui: Dialog,
    scale: f32,
    buffer: Option<LayerBuffer>,
}
impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            if GetCapture() == self.hwnd {
                ReleaseCapture();
            }
            DestroyWindow(self.hwnd);
        }
    }
}
impl Window {
    unsafe fn create(content: Content, fonts: &Fonts) -> Option<Self> {
        let class = wide("Thermo.Dialog.1");
        let instance = GetModuleHandleW(null());
        let mut wc: WNDCLASSW = zeroed();
        wc.hInstance = instance;
        wc.lpfnWndProc = Some(proc);
        wc.lpszClassName = class.as_ptr();
        wc.hIcon = LoadIconW(instance, 1usize as _);
        if RegisterClassW(&wc) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
            return None;
        }
        let p = cursor();
        // The widget may be pinned at HWND_BOTTOM or HWND_TOPMOST. An independent
        // window can take focus and let the web browser come to the front.
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_APPWINDOW,
            class.as_ptr(),
            wide(content.title()).as_ptr(),
            WS_POPUP,
            p[0],
            p[1],
            1,
            1,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if hwnd.is_null() {
            return None;
        }
        let mut win = Self {
            hwnd,
            ui: Dialog::new(content, fonts),
            scale: 1.,
            buffer: None,
        };
        if !win.paint(fonts, true) {
            return None;
        }
        win.raise();
        Some(win)
    }
    unsafe fn raise(&self) {
        ShowWindow(
            self.hwnd,
            if IsIconic(self.hwnd) != 0 {
                SW_RESTORE
            } else {
                SW_SHOW
            },
        );
        SetForegroundWindow(self.hwnd);
        SetFocus(self.hwnd);
    }

    unsafe fn paint(&mut self, fonts: &Fonts, center: bool) -> bool {
        let mut r: RECT = zeroed();
        GetWindowRect(self.hwnd, &mut r);
        let point = [(r.left + r.right) / 2, (r.top + r.bottom) / 2];
        let (work, dpi) = work_area(point);
        let (aw, ah) = (
            (work.right - work.left).max(64),
            (work.bottom - work.top).max(64),
        );
        self.scale = dpi.min(aw as f32 / self.ui.w).min(ah as f32 / self.ui.h);
        let frame = self.ui.render(fonts, self.scale);
        let dx = (aw - frame.width() as i32).max(0);
        let dy = (ah - frame.height() as i32).max(0);
        let pos = if center {
            [work.left + dx / 2, work.top + dy / 2]
        } else {
            [
                r.left.clamp(work.left, work.left + dx),
                r.top.clamp(work.top, work.top + dy),
            ]
        };
        present(&mut self.buffer, self.hwnd, pos, &frame)
    }

    unsafe fn activate(&mut self, id: Control, close_after_copy: bool) -> bool {
        match id {
            Control::Close | Control::Cross => return true,
            Control::Copy => {
                if copy(self.hwnd, &self.ui.content.copy_text()) {
                    self.ui.notice = "";
                    return close_after_copy;
                }
                self.ui.notice = "Не удалось скопировать текст. Повторите попытку.";
            }
            Control::Pawn => {
                self.ui.notice = if open(self.hwnd, std::ffi::OsStr::new(PAWN_URL)) {
                    ""
                } else {
                    "Не удалось открыть https://pawnio.eu/ в браузере."
                };
            }
        }
        false
    }

    // Returns true only when this window should be closed.
    pub(super) unsafe fn input(&mut self, m: &MSG, fonts: &Fonts) -> bool {
        let x = m.lParam as i16 as f32 / self.scale;
        let y = (m.lParam >> 16) as i16 as f32 / self.scale;
        let hit = self.ui.hit(x, y);
        match m.message {
            WM_CLOSE | DISMISS => return true,
            WM_SYSKEYDOWN if m.wParam as u16 == VK_F4 => return true,
            RESIZE => {}
            WM_MOUSEMOVE => {
                let mut track = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: self.hwnd,
                    dwHoverTime: 0,
                };
                TrackMouseEvent(&mut track);
                let pointer = if hit == Some(Control::Pawn) {
                    IDC_HAND
                } else {
                    IDC_ARROW
                };
                SetCursor(LoadCursorW(null_mut(), pointer));
                if self.ui.hover == hit {
                    return false;
                }
                self.ui.hover = hit;
            }
            LEAVE => {
                if self.ui.hover.take().is_none() {
                    return false;
                }
            }
            CANCEL => {
                if GetCapture() == self.hwnd || self.ui.pressed.take().is_none() {
                    return false;
                }
            }
            WM_LBUTTONDOWN => {
                if let Some(id) = hit {
                    self.ui.press(id);
                    SetCapture(self.hwnd);
                } else if y < HEADER {
                    let pos = (m.pt.x as u16 as u32) | ((m.pt.y as u16 as u32) << 16);
                    SendMessageW(self.hwnd, WM_NCLBUTTONDOWN, HTCAPTION as _, pos as LPARAM);
                    return false;
                } else {
                    return false;
                }
            }
            WM_LBUTTONUP => {
                if GetCapture() != self.hwnd {
                    self.ui.pressed = None;
                    return false;
                }
                ReleaseCapture();
                if let Some(id) = self.ui.release(hit) {
                    if self.activate(id, true) {
                        return true;
                    }
                }
            }
            WM_KEYDOWN => match m.wParam as u16 {
                VK_ESCAPE => return true,
                VK_TAB => self.ui.tab(GetKeyState(VK_SHIFT as i32) < 0),
                VK_RETURN | VK_SPACE if m.lParam & (1 << 30) == 0 => {
                    if self.activate(self.ui.focus, true) {
                        return true;
                    }
                }
                VK_C if GetKeyState(VK_CONTROL as i32) < 0 => {
                    self.activate(Control::Copy, false);
                }
                _ => return false,
            },
            _ => {
                TranslateMessage(m);
                DispatchMessageW(m);
                return false;
            }
        }
        IsIconic(self.hwnd) == 0 && !self.paint(fonts, false)
    }
}
pub(super) unsafe fn show(slot: &mut Option<Window>, content: Content, fonts: &Fonts) {
    if let Some(existing) = slot {
        if existing.ui.content == content {
            existing.raise();
            if existing.paint(fonts, false) {
                return;
            }
        }
    }
    *slot = Window::create(content, fonts);
    if slot.is_none() {
        // Last resort when creating or rendering the custom window itself failed.
        MessageBoxW(
            null_mut(),
            wide(&content.copy_text()).as_ptr(),
            wide(content.title()).as_ptr(),
            MB_OK,
        );
    }
}

// Fatal errors before the application's main message loop starts.
pub(super) unsafe fn startup(text: &'static str) {
    let fonts = Fonts::load();
    let mut slot = None;
    show(&mut slot, Content::Error(text), &fonts);
    if let Some(mut window) = slot {
        let mut m: MSG = zeroed();
        loop {
            let code = GetMessageW(&mut m, null_mut(), 0, 0);
            if code <= 0 {
                if code == 0 {
                    PostQuitMessage(m.wParam as i32);
                }
                break;
            }
            if m.hwnd == window.hwnd {
                if window.input(&m, &fonts) {
                    break;
                }
            } else {
                TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
    }
}
