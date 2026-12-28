mod backdrop;
mod dialogs;
use crate::dialog::Content;
use crate::{
    menu::{Key, Menu, BLUR_END, BLUR_MENU, DEVICE_MENU, TRANSPARENCY_END, TRANSPARENCY_MENU},
    model::*,
    monitor::process::Probe,
    paint::{Fonts, WIDGET_RADIUS},
    view::*,
};
use backdrop::Backdrop;
use std::{
    env, fs, io,
    mem::{size_of, zeroed},
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::{LibraryLoader::GetModuleHandleW, Threading::CreateMutexW},
    UI::{HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
};
const TRAY: u32 = WM_APP + 10;
const TRAY_ACTION: u32 = WM_APP + 11;
const REFRESH: u32 = WM_APP + 12;
const RESCAN: u32 = WM_APP + 13;
const TASKBAR: u32 = WM_APP + 14;
const SHOW: u32 = WM_APP + 15;
const LEAVE: u32 = 0x02a3; // WM_MOUSELEAVE
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn config_path() -> io::Result<PathBuf> {
    let dir = env::var_os("LOCALAPPDATA").ok_or_else(|| io::Error::other("LOCALAPPDATA"))?;
    Ok(PathBuf::from(dir).join("Thermo"))
}
fn load_config(dir: &Path) -> Config {
    let file = dir.join("settings.json");
    let Ok(data) = fs::read(&file) else {
        return Config::default();
    };
    if let Ok(c) = serde_json::from_slice::<Config>(&data) {
        c.validated()
    } else {
        let _ = fs::rename(file, dir.join("settings.invalid.json"));
        Config::default()
    }
}
fn store_config(dir: &Path, c: &Config) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let tmp = dir.join("settings.tmp");
    fs::write(&tmp, serde_json::to_vec_pretty(c)?)?;
    fs::rename(tmp, dir.join("settings.json"))
}

unsafe fn work_area(pos: [i32; 2]) -> (RECT, f32) {
    let mon = MonitorFromPoint(
        POINT {
            x: pos[0],
            y: pos[1],
        },
        MONITOR_DEFAULTTONEAREST,
    );
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(mon, &mut mi) == 0 {
        mi.rcWork = RECT {
            left: 0,
            top: 0,
            right: GetSystemMetrics(SM_CXSCREEN),
            bottom: GetSystemMetrics(SM_CYSCREEN),
        }
    }
    let (mut x, mut y) = (96, 96);
    if GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut x, &mut y) != 0 {
        x = GetDpiForSystem();
    }
    (mi.rcWork, x.clamp(72, 768) as f32 / 96.)
}
unsafe fn cursor() -> [i32; 2] {
    let mut p = zeroed();
    GetCursorPos(&mut p);
    [p.x, p.y]
}
// One top-down 32-bit DIB per visible menu size. The handles never leave
// the UI thread, and the original bitmap is restored before deletion.
struct LayerBuffer {
    mem: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u32,
    size: [i32; 2],
}
impl Drop for LayerBuffer {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.mem, self.old);
            DeleteObject(self.bmp);
            DeleteDC(self.mem);
        }
    }
}
impl LayerBuffer {
    unsafe fn new([w, h]: [i32; 2]) -> Option<Self> {
        let mem = CreateCompatibleDC(null_mut());
        if mem.is_null() {
            return None;
        }
        let mut info: BITMAPINFO = zeroed();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..zeroed()
        };
        let mut ptr = null_mut();
        let bmp = CreateDIBSection(mem, &info, DIB_RGB_COLORS, &mut ptr, null_mut(), 0);
        if bmp.is_null() {
            DeleteDC(mem);
            return None;
        }
        let old = if ptr.is_null() {
            null_mut()
        } else {
            SelectObject(mem, bmp)
        };
        if old.is_null() {
            DeleteObject(bmp);
            DeleteDC(mem);
            return None;
        }
        Some(Self {
            mem,
            bmp,
            old,
            bits: ptr.cast(),
            size: [w, h],
        })
    }
}
unsafe fn present(
    slot: &mut Option<LayerBuffer>,
    hwnd: HWND,
    pos: [i32; 2],
    pm: &tiny_skia::Pixmap,
) -> bool {
    let size = [pm.width() as i32, pm.height() as i32];
    if slot.as_ref().map(|b| b.size) != Some(size) {
        *slot = LayerBuffer::new(size);
    }
    let Some(buffer) = slot else { return false };
    // 32-bpp DIB rows have no padding. Swap R/B without changing the
    // premultiplied green or alpha channel. Every pixel is written once.
    for (i, pixel) in pm.data().chunks_exact(4).enumerate() {
        let rgba = u32::from_le_bytes(pixel.try_into().unwrap());
        let bgra = (rgba & 0xff00_ff00) | (rgba & 0x00ff_00ff).rotate_left(16);
        buffer.bits.add(i).write(bgra);
    }
    let alpha = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: 255,
        AlphaFormat: AC_SRC_ALPHA as u8,
    };
    UpdateLayeredWindow(
        hwnd,
        null_mut(),
        &POINT {
            x: pos[0],
            y: pos[1],
        },
        &SIZE {
            cx: size[0],
            cy: size[1],
        },
        buffer.mem,
        &POINT { x: 0, y: 0 },
        0,
        &alpha,
        ULW_ALPHA,
    ) != 0
}
unsafe fn tray(hwnd: HWND, icon: HICON, op: u32, st: &State) -> bool {
    let mut t: NOTIFYICONDATAW = zeroed();
    t.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    t.hWnd = hwnd;
    t.uID = 1;
    t.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    t.hIcon = icon;
    t.uCallbackMessage = TRAY;
    let mut tip = match st.status {
        Status::Demo => "Thermo · демо",
        Status::Lost => "Thermo · ошибка чтения",
        Status::Scanning => "Thermo · поиск датчиков",
        Status::Live => "Thermo",
    }
    .to_owned();
    for (_, d) in st.available() {
        let v = d
            .value(&st.cfg.limits(d))
            .map(|n| format!("{n}°C"))
            .unwrap_or_else(|| "—".into());
        tip.push_str(&format!("\n{}  {}", d.label, v))
    }
    for (out, ch) in t.szTip[..127].iter_mut().zip(tip.encode_utf16()) {
        *out = ch;
    }
    Shell_NotifyIconW(op, &t) != 0
}
const DISMISS: u32 = WM_APP + 16;
const MENU_CLASS: &str = "Thermo.PopupMenu.1";

// The popup is a separate tool window. Messages sent synchronously by User32
// are forwarded to the outer loop so it remains the only owner of App.
unsafe extern "system" fn popup_proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_KILLFOCUS | WM_CANCELMODE | WM_CAPTURECHANGED | WM_CLOSE => {
            PostMessageW(h, DISMISS, 0, 0);
            0
        }
        WM_ERASEBKGND => 1,
        _ => DefWindowProcW(h, msg, w, l),
    }
}

struct Popup {
    hwnd: HWND,
    origin: [i32; 2],
    menu: Menu,
    buffers: [Option<LayerBuffer>; 3],
}
impl Drop for Popup {
    fn drop(&mut self) {
        unsafe {
            KillTimer(self.hwnd, 1);
            if GetCapture() == self.hwnd {
                ReleaseCapture();
            }
            DestroyWindow(self.hwnd);
        }
    }
}
impl Popup {
    unsafe fn open(owner: HWND, st: &State, fonts: &Fonts) -> Option<Self> {
        let p = cursor();
        SetForegroundWindow(owner);
        let (r, dpi) = work_area(p);
        let work = [r.right - r.left, r.bottom - r.top];
        if work[0] < 64 || work[1] < 64 {
            return None;
        }
        let menu = Menu::new(st, fonts, work, [p[0] - r.left, p[1] - r.top], dpi);
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            wide(MENU_CLASS).as_ptr(),
            null(),
            WS_POPUP,
            p[0],
            p[1],
            1,
            1,
            owner,
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        if hwnd.is_null() {
            return None;
        }
        let mut popup = Self {
            hwnd,
            origin: [r.left, r.top],
            menu,
            buffers: [None, None, None],
        };
        if !popup.redraw(fonts) || SetTimer(hwnd, 1, 16, None) == 0 {
            return None;
        }
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        SetFocus(hwnd);
        SetCapture(hwnd);
        Some(popup)
    }
    unsafe fn redraw(&mut self, fonts: &Fonts) -> bool {
        let (pos, pm) = self.menu.frame(fonts);
        present(
            &mut self.buffers[self.menu.depth()],
            self.hwnd,
            [pos[0] + self.origin[0], pos[1] + self.origin[1]],
            &pm,
        )
    }
    unsafe fn input(&mut self, m: &MSG, fonts: &Fonts) -> Option<i32> {
        let p = [m.pt.x - self.origin[0], m.pt.y - self.origin[1]];
        let now = Instant::now();
        match m.message {
            DISMISS => return Some(0),
            WM_MOUSEMOVE | WM_TIMER => {
                if m.message == WM_TIMER
                    && (GetCapture() != self.hwnd || GetForegroundWindow() != self.hwnd)
                {
                    return Some(0);
                }
                // Follow the current cursor if a frame took longer than a mouse
                // report. Button events below still use the original MSG point.
                let [x, y] = cursor();
                self.menu
                    .motion([x - self.origin[0], y - self.origin[1]], now);
                self.menu.tick(now, fonts);
            }
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
                if self.menu.outside(p) {
                    return Some(0);
                }
            }
            WM_LBUTTONUP | WM_RBUTTONUP => {
                if let Some(id) = self.menu.click(p, fonts) {
                    return Some(id);
                }
            }
            WM_MOUSEWHEEL => {
                let delta = (m.wParam >> 16) as i16;
                self.menu.wheel(p, -3 * i32::from(delta.signum()));
            }
            WM_KEYDOWN => {
                let key = match m.wParam as u16 {
                    VK_ESCAPE => Key::Escape,
                    VK_UP => Key::Up,
                    VK_DOWN => Key::Down,
                    VK_HOME => Key::Home,
                    VK_END => Key::End,
                    VK_LEFT => Key::Left,
                    VK_RIGHT => Key::Right,
                    VK_RETURN | VK_SPACE => Key::Enter,
                    VK_F5 => return Some(3),
                    _ => return None,
                };
                if let Some(id) = self.menu.key(key, fonts) {
                    return Some(id);
                }
            }
            _ => {
                TranslateMessage(m);
                DispatchMessageW(m);
            }
        }
        if self.menu.dirty && !self.redraw(fonts) {
            return Some(0);
        }
        None
    }
}

struct Drag {
    origin: [i32; 2],
    pos: [i32; 2],
    moved: bool,
    action: Option<Action>,
}
struct App {
    hwnd: HWND,
    icon: HICON,
    fonts: Fonts,
    st: State,
    view: Option<View>,
    scale: f32,
    at: [i32; 2],
    hover: Option<Action>,
    drag: Option<Drag>,
    popup: Option<Popup>,
    dialog: Option<dialogs::Window>,
    config: PathBuf,
    probe: Option<Probe>,
    deadline: Instant,
    shown: bool,
    backdrop: Backdrop,
    refresh_backdrop: bool,
}
impl App {
    fn new(hwnd: HWND, icon: HICON, dir: PathBuf, demo: bool) -> Self {
        let st = if demo {
            State::demo()
        } else {
            State {
                cfg: load_config(&dir),
                devices: placeholders(),
                ..State::default()
            }
        };
        Self {
            hwnd,
            icon,
            fonts: Fonts::load(),
            st,
            view: None,
            scale: 1.,
            at: [0, 0],
            hover: None,
            drag: None,
            popup: None,
            dialog: None,
            config: dir,
            probe: None,
            deadline: Instant::now(),
            shown: false,
            backdrop: Backdrop::default(),
            refresh_backdrop: false,
        }
    }
    fn save(&mut self) {
        if self.st.status != Status::Demo {
            self.st.save_error = store_config(&self.config, &self.st.cfg).is_err();
        }
    }
    fn lost(&mut self) {
        self.popup = None;
        for d in &mut self.st.devices {
            d.sensors.clear();
        }
        self.probe = None;
        self.st.status = Status::Lost;
        self.deadline = Instant::now() + Duration::from_secs(20);
    }
    fn restart(&mut self) {
        self.popup = None;
        if self.st.status == Status::Demo {
            return;
        }
        self.probe = None;
        for d in &mut self.st.devices {
            d.sensors.clear()
        }
        self.st.status = Status::Scanning;
        match Probe::start(self.st.cfg.seconds, &self.config) {
            Ok(p) => self.probe = Some(p),
            Err(err) => {
                let _ = fs::write(self.config.join("startup-error.txt"), err.to_string());
                self.lost()
            }
        }
        self.redraw();
    }
    fn tick(&mut self) {
        if self.st.status == Status::Demo {
            return;
        }
        if let Some(probe) = self.probe.as_mut() {
            let before = self.st.index().is_some();
            match probe.check() {
                Ok(Some(devices)) => {
                    if devices == self.st.devices && self.st.status == Status::Live {
                        return;
                    }
                    // Commands refer to probe indices. Discard an open snapshot
                    // if hot-plugging or sensor loss changes the set of devices.
                    if self.popup.is_some()
                        && self.st.available().map(|(i, d)| (i, &d.key)).ne(devices
                            .iter()
                            .enumerate()
                            .filter(|(_, d)| !d.sensors.is_empty())
                            .map(|(i, d)| (i, &d.key)))
                    {
                        self.popup = None;
                    }
                    self.st.load(devices);
                }
                Ok(None) => return,
                Err(()) => self.lost(),
            }
            if self.drag.is_none() {
                self.redraw();
            }
            if before != self.st.index().is_some() {
                self.order();
            }
        } else if Instant::now() >= self.deadline {
            self.restart()
        }
    }
    fn order(&mut self) {
        unsafe {
            let target = if self.st.cfg.top {
                HWND_TOPMOST
            } else if self.st.index().is_some() {
                HWND_TOP
            } else {
                HWND_BOTTOM
            };
            let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
            if !self.st.cfg.top {
                SetWindowPos(self.hwnd, HWND_NOTOPMOST, 0, 0, 0, 0, flags);
            }
            SetWindowPos(self.hwnd, target, 0, 0, 0, 0, flags);
            self.backdrop.follow(self.hwnd);
        }
    }
    fn redraw(&mut self) {
        let cfg = &self.st.cfg;
        let (r, dpi) = unsafe { work_area(cfg.pos.unwrap_or([0, 0])) };
        let (w, h) = self.st.size();
        let aw = (r.right - r.left).max(64);
        let ah = (r.bottom - r.top).max(64);
        self.scale = (dpi * cfg.scale as f32 / 100.)
            .min(aw as f32 / w)
            .min(ah as f32 / h)
            .clamp(0.1, 5.);
        let frame = self.st.draw(&self.fonts, self.scale, self.hover);
        let (pw, ph) = (frame.pixels.width() as i32, frame.pixels.height() as i32);
        let [x, y] = cfg.pos.unwrap_or([r.right - pw - 32, r.top + 32]);
        self.at = [
            x.clamp(r.left, (r.right - pw).max(r.left)),
            y.clamp(r.top, (r.bottom - ph).max(r.top)),
        ];
        if cfg.pos.is_none() && self.st.index().is_none() {
            self.st.cfg.pos = Some(self.at);
        }
        unsafe {
            if present(&mut None, self.hwnd, self.at, &frame.pixels) {
                let bounds = [pw, ph, (2. * WIDGET_RADIUS * self.scale).round() as i32];
                let transparency = self.st.widget_transparency();
                self.backdrop.sync(
                    self.hwnd,
                    bounds,
                    self.st.cfg.blur,
                    transparency,
                    std::mem::take(&mut self.refresh_backdrop),
                );
            } else if !self.shown {
                dialogs::startup("Windows не удалось отобразить окно Thermo.");
                PostQuitMessage(1);
            }
            if self.shown {
                tray(self.hwnd, self.icon, NIM_MODIFY, &self.st);
            }
        }
        self.view = Some(frame);
    }
    fn activate(&mut self, a: Action) {
        if a == Action::Retry {
            self.restart();
            return;
        }
        let panel = self.st.index().is_some();
        if self.st.act(a) {
            self.save()
        }
        self.hover = None;
        self.redraw();
        if panel != self.st.index().is_some() {
            self.order();
            if !panel {
                unsafe {
                    SetForegroundWindow(self.hwnd);
                }
            }
        }
    }
    fn hit(&self, p: [i32; 2]) -> Option<Action> {
        self.view.as_ref()?.hit(
            (p[0] - self.at[0]) as f32 / self.scale,
            (p[1] - self.at[1]) as f32 / self.scale,
        )
    }
    unsafe fn moved(&mut self) {
        let now = cursor();
        if let Some(d) = &mut self.drag {
            let (dx, dy) = (now[0] - d.origin[0], now[1] - d.origin[1]);
            if !d.moved && dx.abs().max(dy.abs()) < 4 {
                return;
            }
            if self.st.cfg.locked {
                // A blocked drag must not turn into a click on release.
                d.action = None;
                return;
            }
            d.moved = true;
            self.at = [d.pos[0] + dx, d.pos[1] + dy];
            SetWindowPos(
                self.hwnd,
                null_mut(),
                self.at[0],
                self.at[1],
                0,
                0,
                SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER,
            );
            self.backdrop.follow(self.hwnd);
            return;
        }
        let a = self.hit(now);
        SetCursor(LoadCursorW(
            null_mut(),
            if a.is_some() {
                IDC_HAND
            } else if self.st.cfg.locked {
                IDC_ARROW
            } else {
                IDC_SIZEALL
            },
        ));
        if self.hover != a {
            self.hover = a;
            self.redraw();
        }
        let mut track = TRACKMOUSEEVENT {
            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
            dwFlags: TME_LEAVE,
            hwndTrack: self.hwnd,
            dwHoverTime: 0,
        };
        TrackMouseEvent(&mut track);
    }
    unsafe fn up(&mut self) {
        if let Some(d) = self.drag.take() {
            ReleaseCapture();
            if d.moved {
                let [x, y] = self.at;
                let (r, _) = work_area(cursor());
                self.st.cfg.pos =
                    Some([x.clamp(r.left, r.right - 1), y.clamp(r.top, r.bottom - 1)]);
                self.hover = None;
                self.redraw();
                self.st.cfg.pos = Some(self.at);
                self.save();
            } else if let Some(action) = d.action.filter(|a| Some(*a) == self.hit(cursor())) {
                self.activate(action)
            } else {
                self.redraw()
            }
        }
    }
    unsafe fn popup(&mut self) {
        if self.drag.take().is_some() {
            ReleaseCapture();
        }
        self.popup = None;
        if self.hover.take().is_some() {
            self.redraw();
        }
        self.popup = Popup::open(self.hwnd, &self.st, &self.fonts);
        if self.popup.is_none() {
            self.show_dialog(Content::Error("Не удалось открыть меню Thermo."));
        }
    }
    unsafe fn show_dialog(&mut self, content: Content) {
        dialogs::show(&mut self.dialog, content, &self.fonts);
    }
    unsafe fn command(&mut self, id: i32) {
        if id >= DEVICE_MENU {
            let command = (id - DEVICE_MENU) as usize;
            let i = command / 2;
            if command % 2 == 0 {
                self.activate(Action::Open(i));
            } else {
                self.activate(Action::ToggleVisibility(i));
            }
            self.order();
            return;
        }
        match id {
            1 => self.st.cfg.top = !self.st.cfg.top,
            9 => self.st.cfg.locked = !self.st.cfg.locked,
            10 => self.st.cfg.theme = Theme::Dark,
            11 => self.st.cfg.theme = Theme::Light,
            12 => self.st.toggle_read_only(),
            BLUR_MENU..=BLUR_END => {
                self.st.cfg.blur = Blur::LEVELS[(id - BLUR_MENU) as usize];
                self.backdrop.retry_if_failed();
            }
            TRANSPARENCY_MENU..=TRANSPARENCY_END => {
                self.st.cfg.background_transparency = (id - TRANSPARENCY_MENU) as u32;
            }
            2 => self.st.cfg.names = !self.st.cfg.names,
            3 => {
                self.restart();
            }
            4 if self.st.cfg.can_center() => {
                let (r, _) = work_area(cursor());
                let (w, h) = self.st.size();
                self.st.cfg.pos = Some([
                    (r.right + r.left - (w * self.scale) as i32) / 2,
                    (r.bottom + r.top - (h * self.scale) as i32) / 2,
                ]);
            }
            5 => {
                if fs::create_dir_all(&self.config).is_err()
                    || !dialogs::open(self.hwnd, self.config.as_os_str())
                {
                    self.show_dialog(Content::Error("Не удалось открыть папку настроек Thermo."));
                }
                return;
            }
            6 => return self.show_dialog(Content::About),
            7 => {
                PostQuitMessage(0);
                return;
            }
            8 => {
                let path = self.config.join(if self.st.status == Status::Demo {
                    "demo.txt"
                } else {
                    "temperatures.txt"
                });
                if fs::create_dir_all(&self.config)
                    .and_then(|_| fs::write(&path, self.st.report()))
                    .is_ok()
                {
                    if !dialogs::open(self.hwnd, path.as_os_str()) {
                        self.show_dialog(Content::Error("Снимок сохранён в папке настроек Thermo. Открыть его автоматически не удалось."));
                    }
                } else {
                    self.show_dialog(Content::Error("Не удалось сохранить список температур."));
                }
                return;
            }
            165..=300 => self.st.cfg.scale = (id - 100) as u32,
            402..=408 => {
                self.st.cfg.columns = (id - 400) as usize;
                self.st.page = 0;
            }
            501..=510 => {
                self.st.cfg.seconds = (id - 500) as u32;
                self.restart();
            }
            _ => {}
        }
        if matches!(id, 1 | 2 | 4 | 9..=12 | 165..=300 | 402..=408 | 501..=510 | TRANSPARENCY_MENU..=TRANSPARENCY_END | BLUR_MENU..=BLUR_END)
        {
            self.save();
        }
        self.redraw();
        self.order()
    }
    // Keep ownership in the outer message loop. Win32 can re-enter wnd_proc
    // during calls like SetWindowPos, ReleaseCapture and DestroyWindow.
    unsafe fn event(&mut self, m: &MSG) -> bool {
        if let Some(window) = self.dialog.as_mut() {
            if m.hwnd == window.hwnd {
                if window.input(m, &self.fonts) {
                    self.dialog = None;
                }
                return true;
            }
        }
        if let Some(popup) = self.popup.as_mut() {
            if m.hwnd == popup.hwnd {
                if let Some(id) = popup.input(m, &self.fonts) {
                    self.popup = None;
                    self.command(id);
                }
                return true;
            }
        }
        if m.hwnd != self.hwnd {
            return false;
        }
        if matches!(m.message, REFRESH | SHOW | TASKBAR)
            || (m.message == TRAY_ACTION && m.lParam as u32 == WM_LBUTTONUP)
        {
            self.popup = None;
        }
        match m.message {
            WM_TIMER if m.wParam == 1 => {
                if self.drag.is_some() && GetCapture() != self.hwnd {
                    self.drag = None;
                    self.redraw();
                }
                self.tick();
                self.backdrop.follow(self.hwnd);
            }
            WM_LBUTTONDOWN => {
                let pos = cursor();
                self.drag = Some(Drag {
                    origin: pos,
                    pos: self.at,
                    moved: false,
                    action: self.hit(pos),
                });
                SetCapture(self.hwnd);
            }
            WM_MOUSEMOVE => self.moved(),
            WM_LBUTTONUP => self.up(),
            WM_RBUTTONUP => self.popup(),
            LEAVE => {
                if self.hover.take().is_some() && self.drag.is_none() {
                    self.redraw()
                }
            }
            WM_MOUSEWHEEL => {
                let k = if ((m.wParam >> 16) as i16) > 0 { 1 } else { -1 };
                match self.hit(cursor()) {
                    Some(Action::Step(r, _)) => self.activate(Action::Step(r, k)),
                    Some(Action::Source(_)) => self.activate(Action::Source(-k)),
                    _ if self.st.index().is_some() => self.activate(Action::Turn(-k)),
                    _ if self.st.pages() > 1 => self.activate(Action::Page(-k)),
                    _ => {}
                }
            }
            WM_KEYDOWN => match m.wParam as u16 {
                VK_ESCAPE | VK_RETURN if self.st.index().is_some() => self.activate(Action::Done),
                VK_LEFT | VK_RIGHT if self.st.index().is_some() => {
                    self.activate(Action::Turn(if m.wParam as u16 == VK_LEFT {
                        -1
                    } else {
                        1
                    }))
                }
                VK_F5 => self.restart(),
                _ => return false,
            },
            TRAY_ACTION => match m.lParam as u32 {
                WM_RBUTTONUP | WM_CONTEXTMENU => self.popup(),
                WM_LBUTTONUP if self.st.cfg.read_only => {
                    PostMessageW(self.hwnd, SHOW, 0, 0);
                }
                WM_LBUTTONUP => {
                    ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                    let first = self.st.visible().next().map(|(i, _)| i);
                    if let (None, Some(i)) = (self.st.index(), first) {
                        self.activate(Action::Open(i));
                    } else {
                        self.order();
                        SetForegroundWindow(self.hwnd);
                    }
                }
                _ => {}
            },
            SHOW => {
                ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                self.redraw();
                SetWindowPos(
                    self.hwnd,
                    if self.st.cfg.top {
                        HWND_TOPMOST
                    } else {
                        HWND_TOP
                    },
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
                self.backdrop.follow(self.hwnd);
            }
            RESCAN => self.restart(),
            TASKBAR => {
                tray(self.hwnd, self.icon, NIM_ADD, &self.st);
                self.order();
            }
            REFRESH => {
                self.refresh_backdrop = true;
                if self.drag.is_none() {
                    self.redraw();
                    self.order();
                }
            }
            _ => return false,
        }
        true
    }
}

unsafe extern "system" fn wnd_proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_CLOSE | WM_DESTROY => {
            PostQuitMessage(0);
            return 0;
        }
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as isize,
        WM_ERASEBKGND => return 1,
        WM_DPICHANGED | WM_DISPLAYCHANGE | WM_SETTINGCHANGE | WM_DWMCOMPOSITIONCHANGED => {
            PostMessageW(h, REFRESH, 0, 0);
            return 0;
        }
        WM_POWERBROADCAST if w as u32 == PBT_APMRESUMEAUTOMATIC => {
            PostMessageW(h, RESCAN, 0, 0);
            return 1;
        }
        TRAY => {
            PostMessageW(h, TRAY_ACTION, w, l);
            return 0;
        }
        _ if msg >= 0xc000 && msg == RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) => {
            PostMessageW(h, TASKBAR, 0, 0);
            return 0;
        }
        _ => {}
    }
    DefWindowProcW(h, msg, w, l)
}
pub fn run() {
    unsafe {
        let demo = env::args_os().skip(1).any(|s| s == "--demo");
        let Ok(dir) = config_path() else {
            dialogs::startup("Не найдена папка LOCALAPPDATA.");
            return;
        };
        let class = wide(if demo {
            "Thermo.Demo.1"
        } else {
            "Thermo.Desktop.1"
        });
        let mutex = CreateMutexW(null(), 0, class.as_ptr());
        if !mutex.is_null() && GetLastError() == ERROR_ALREADY_EXISTS {
            let existing = FindWindowW(class.as_ptr(), null());
            if !existing.is_null() {
                PostMessageW(existing, SHOW, 0, 0);
            }
            CloseHandle(mutex);
            return;
        }
        let instance = GetModuleHandleW(null());
        let icon = LoadIconW(instance, 1usize as _);
        let wc = WNDCLASSW {
            hInstance: instance,
            lpszClassName: class.as_ptr(),
            lpfnWndProc: Some(wnd_proc),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hIcon: icon,
            ..zeroed()
        };
        let _ = RegisterWindowMessageW(wide("TaskbarCreated").as_ptr());
        if RegisterClassW(&wc) == 0 {
            dialogs::startup("Не удалось зарегистрировать окно Thermo.");
            return;
        }
        let popup_class = wide(MENU_CLASS);
        let popup_wc = WNDCLASSW {
            hInstance: instance,
            lpszClassName: popup_class.as_ptr(),
            lpfnWndProc: Some(popup_proc),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..zeroed()
        };
        if RegisterClassW(&popup_wc) == 0 {
            dialogs::startup("Не удалось зарегистрировать окно меню Thermo.");
            return;
        }
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW,
            class.as_ptr(),
            wide("Thermo").as_ptr(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if hwnd.is_null() {
            dialogs::startup("Не удалось создать окно Thermo.");
            return;
        }
        let mut app = App::new(hwnd, icon, dir, demo);
        app.redraw();
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        app.order();
        app.shown = true;
        tray(hwnd, icon, NIM_ADD, &app.st);
        SetTimer(hwnd, 1, 500, None);
        if !demo {
            app.restart();
        }
        let mut m: MSG = zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            if app.event(&m) {
                continue;
            }
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        app.popup = None;
        app.dialog = None;
        KillTimer(hwnd, 1);
        tray(hwnd, icon, NIM_DELETE, &app.st);
        DestroyWindow(hwnd);
        drop(app);
        if !mutex.is_null() {
            CloseHandle(mutex);
        }
    }
}
