// An unredirected window directly below Thermo hosts just the blur.
// Buttons, text and gauges stay in the original per-pixel-alpha window.
use super::*;
use windows::{
    core::{Interface, Result as WinResult},
    Foundation::Numerics::Vector2,
    System::{DispatcherQueue, DispatcherQueueController},
    Win32::{
        Foundation::HWND as WinHwnd,
        Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED},
        System::WinRT::{
            Composition::ICompositorDesktopInterop, DispatcherQueueOptions, RoInitialize,
            RoUninitialize, DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT, RO_INIT_SINGLETHREADED,
        },
    },
    UI::{
        Composition::{
            CompositionRoundedRectangleGeometry, Compositor, Desktop::DesktopWindowTarget,
            SpriteVisual,
        },
        ViewManagement::UISettings,
    },
};
use windows_sys::Win32::System::{
    LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32},
    SystemInformation::{GetVersionExW, OSVERSIONINFOW},
};

mod gaussian;
type StageResult<T> = Result<T, String>;
trait Trace<T> {
    fn stage(self, name: &str) -> StageResult<T>;
}
impl<T> Trace<T> for WinResult<T> {
    fn stage(self, name: &str) -> StageResult<T> {
        self.map_err(|e| format!("{name} (0x{:08X}) {}", e.code().0 as u32, e.message()))
    }
}

fn last_error(name: &str) -> String {
    format!("{name}: {}", io::Error::last_os_error())
}
const CLASS: &str = "Thermo.Backdrop.1";

unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_NCHITTEST => -1, // HTTRANSPARENT
        WM_MOUSEACTIVATE => MA_NOACTIVATE as isize,
        WM_ERASEBKGND => 1,
        WM_CLOSE => 0,
        _ => DefWindowProcW(h, msg, w, l),
    }
}

// One dispatcher for the UI thread, not one per opening of the menu.
// Delay-load the queue entry point so older Windows builds can still launch.
struct Runtime {
    compositor: Option<Compositor>,
    queue: Option<DispatcherQueueController>,
}
impl Runtime {
    unsafe fn start() -> StageResult<Self> {
        RoInitialize(RO_INIT_SINGLETHREADED).stage("RoInitialize")?;
        let mut rt = Runtime {
            compositor: None,
            queue: None,
        };
        if DispatcherQueue::GetForCurrentThread().is_err() {
            type CreateQueue = unsafe extern "system" fn(
                DispatcherQueueOptions,
                *mut *mut std::ffi::c_void,
            ) -> i32;
            // The queue shuts down asynchronously. Retain the module for
            // the process lifetime, including callbacks during shutdown.
            static CREATE: std::sync::OnceLock<Option<CreateQueue>> = std::sync::OnceLock::new();
            let create = (*CREATE.get_or_init(|| {
                let lib = LoadLibraryExW(
                    wide("CoreMessaging.dll").as_ptr(),
                    null_mut(),
                    LOAD_LIBRARY_SEARCH_SYSTEM32,
                );
                if lib.is_null() {
                    return None;
                }
                let f = GetProcAddress(lib, b"CreateDispatcherQueueController\0".as_ptr())?;
                Some(std::mem::transmute::<
                    unsafe extern "system" fn() -> isize,
                    CreateQueue,
                >(f))
            }))
            .ok_or("CoreMessaging!CreateDispatcherQueueController unavailable")?;
            let mut raw = null_mut();
            let options = DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_NONE,
            };
            let hr = create(options, &mut raw);
            if hr < 0 || raw.is_null() {
                return Err(format!(
                    "CreateDispatcherQueueController (0x{:08X})",
                    hr as u32
                ));
            }
            rt.queue = Some(DispatcherQueueController::from_raw(raw));
        }
        rt.compositor = Some(Compositor::new().stage("Compositor")?);
        Ok(rt)
    }
}
impl Drop for Runtime {
    fn drop(&mut self) {
        if let Some(c) = self.compositor.take() {
            let _ = c.Close();
        }
        if let Some(q) = self.queue.take() {
            let _ = q.ShutdownQueueAsync();
        }
        unsafe {
            RoUninitialize();
        }
    }
}

struct Window(HWND);
impl Window {
    unsafe fn create() -> StageResult<Self> {
        let name = wide(CLASS);
        let class = WNDCLASSW {
            hInstance: GetModuleHandleW(null()),
            lpszClassName: name.as_ptr(),
            lpfnWndProc: Some(proc),
            ..zeroed()
        };
        if RegisterClassW(&class) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
            return Err(last_error("RegisterClassW"));
        }
        let hwnd = CreateWindowExW(
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            name.as_ptr(),
            null(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            null_mut(),
            null_mut(),
            class.hInstance,
            null(),
        );
        if hwnd.is_null() {
            return Err(last_error("CreateWindowExW"));
        }
        Ok(Self(hwnd))
    }
    unsafe fn clip_region(&self, [w, h, d]: [i32; 3]) -> StageResult<()> {
        let region = CreateRoundRectRgn(1, 1, w, h, d, d);
        if region.is_null() {
            return Err(last_error("CreateRoundRectRgn"));
        }
        if SetWindowRgn(self.0, region, 0) == 0 {
            let error = last_error("SetWindowRgn");
            DeleteObject(region);
            return Err(error);
        }
        Ok(())
    }
}
impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.0);
        }
    }
}

struct GaussianLayer {
    target: DesktopWindowTarget,
    visual: SpriteVisual,
    clip: Option<CompositionRoundedRectangleGeometry>,
    sigma: f32,
}
impl Drop for GaussianLayer {
    fn drop(&mut self) {
        let _ = self.target.Close();
    }
}
impl GaussianLayer {
    unsafe fn new(c: &Compositor, hwnd: HWND) -> StageResult<Self> {
        let interop = c
            .cast::<ICompositorDesktopInterop>()
            .stage("ICompositorDesktopInterop")?;
        let target = interop
            .CreateDesktopWindowTarget(WinHwnd(hwnd), false)
            .stage("CreateDesktopWindowTarget")?;
        let visual = c.CreateSpriteVisual().stage("CreateSpriteVisual")?;
        // Geometric clips are newer than desktop composition. On older
        // Win10 builds the host window itself supplies the rounded region.
        let clip = c
            .CreateRoundedRectangleGeometry()
            .and_then(|geometry| {
                visual.SetClip(&c.CreateGeometricClipWithGeometry(&geometry)?)?;
                Ok(geometry)
            })
            .ok();
        target.SetRoot(&visual).stage("SetRoot")?;
        Ok(Self {
            target,
            visual,
            clip,
            sigma: 0.,
        })
    }
    unsafe fn update(
        &mut self,
        c: &Compositor,
        window: &Window,
        bounds: [i32; 3],
        sigma: f32,
    ) -> StageResult<()> {
        if self.sigma != sigma {
            let brush = gaussian::brush(c, sigma)?;
            self.visual
                .SetBrush(&brush)
                .stage("SetBrush(GaussianBlur)")?;
            self.sigma = sigma;
        }
        let [w, h, d] = bounds;
        let size = Vector2 {
            X: w as f32,
            Y: h as f32,
        };
        self.visual.SetSize(size).stage("SetSize")?;
        if let Some(clip) = &self.clip {
            let r = (d as f32 / 2. - 1.).max(0.);
            clip.SetOffset(Vector2 { X: 1., Y: 1. })
                .stage("Clip.Offset")?;
            clip.SetSize(Vector2 {
                X: size.X - 2.,
                Y: size.Y - 2.,
            })
            .stage("Clip.Size")?;
            clip.SetCornerRadius(Vector2 { X: r, Y: r })
                .stage("Clip.CornerRadius")?;
        } else {
            window.clip_region(bounds)?;
        }
        Ok(())
    }
}

// Last resort for Windows 10 builds without desktop composition interop.
// This effect only has a single strength and is applied to a separate window.
unsafe fn legacy_blur(window: &Window, bounds: [i32; 3]) -> StageResult<()> {
    #[repr(C)]
    struct CompositionData {
        attribute: u32,
        policy: *mut u32,
        size: usize,
    }
    let user = GetModuleHandleW(wide("user32.dll").as_ptr());
    if user.is_null() {
        return Err(last_error("GetModuleHandleW(user32)"));
    }
    let f = GetProcAddress(user, b"SetWindowCompositionAttribute\0".as_ptr())
        .ok_or("SetWindowCompositionAttribute unavailable")?;
    let set: unsafe extern "system" fn(HWND, *mut CompositionData) -> BOOL = std::mem::transmute(f);
    let mut policy = [3u32, 0, 0, 0]; // ACCENT_ENABLE_BLURBEHIND, no acrylic tint
    let mut data = CompositionData {
        attribute: 19,
        policy: policy.as_mut_ptr(),
        size: size_of::<[u32; 4]>(),
    };
    window.clip_region(bounds)?;
    if set(window.0, &mut data) == 0 {
        return Err(last_error("ACCENT_ENABLE_BLURBEHIND"));
    }
    Ok(())
}

struct Layer {
    gaussian: Option<GaussianLayer>,
    window: Window,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Request {
    bounds: [i32; 3],
    level: Blur,
    transparency: u32,
}

#[derive(Default)]
pub(super) struct Backdrop {
    // Drop the target and window before closing their compositor.
    layer: Option<Layer>,
    runtime: Option<Runtime>,
    request: Option<Request>,
    status: String,
    placement: String,
}
impl Backdrop {
    pub(super) fn retry_if_failed(&mut self) {
        if self
            .layer
            .as_ref()
            .and_then(|layer| layer.gaussian.as_ref())
            .is_none()
        {
            self.request = None;
        }
    }
    unsafe fn apply_gaussian(&mut self, bounds: [i32; 3], sigma: f32) -> StageResult<()> {
        if self.runtime.is_none() {
            self.runtime = Some(Runtime::start()?);
        }
        let c = self
            .runtime
            .as_ref()
            .and_then(|rt| rt.compositor.as_ref())
            .ok_or("Compositor missing")?;
        if self
            .layer
            .as_ref()
            .and_then(|layer| layer.gaussian.as_ref())
            .is_none()
        {
            let window = Window::create()?;
            let gaussian = GaussianLayer::new(c, window.0)?;
            self.layer = Some(Layer {
                gaussian: Some(gaussian),
                window,
            });
        }
        let layer = self.layer.as_mut().ok_or("Layer missing")?;
        let pass = layer.gaussian.as_mut().ok_or("Gaussian layer missing")?;
        pass.update(c, &layer.window, bounds, sigma)
    }
    unsafe fn fallback(&mut self, bounds: [i32; 3]) -> StageResult<()> {
        self.layer = None;
        let window = Window::create()?;
        legacy_blur(&window, bounds)?;
        self.layer = Some(Layer {
            gaussian: None,
            window,
        });
        Ok(())
    }
    pub(super) unsafe fn sync(
        &mut self,
        widget: HWND,
        bounds: [i32; 3],
        level: Blur,
        transparency: u32,
        refresh: bool,
    ) {
        let next = Request {
            bounds,
            level,
            transparency,
        };
        if refresh || self.request != Some(next) {
            if refresh {
                self.layer = None;
            }
            self.request = Some(next);
            self.placement.clear();
            let sigma = level.sigma(transparency);
            if sigma == 0. {
                self.layer = None;
                self.status = "Off".into();
                self.write_status("not requested");
                return;
            }
            self.status = match self.apply_gaussian(bounds, sigma) {
                Ok(()) => {
                    let geometric = self
                        .layer
                        .as_ref()
                        .and_then(|l| l.gaussian.as_ref())
                        .is_some_and(|p| p.clip.is_some());
                    format!(
                        "GaussianBlur | CreateBackdropBrush | clip={}",
                        if geometric { "geometry" } else { "region" }
                    )
                }
                Err(reason) => match self.fallback(bounds) {
                    Ok(()) => {
                        format!("DWM fallback (fixed strength)\r\nGaussianBlur error: {reason}")
                    }
                    Err(error) => format!(
                        "Transparency only\r\nGaussianBlur error: {reason}\r\nDWM error: {error}"
                    ),
                },
            };
        }
        self.follow(widget);
    }

    // Only the latest result is kept. No pixels, sensor names, or window titles.
    fn write_status(&mut self, placement: &str) {
        if self.placement == placement {
            return;
        }
        self.placement = placement.to_owned();
        let Some(req) = self.request else { return };
        let Ok(dir) = config_path() else { return };
        let build = unsafe {
            let mut ver: OSVERSIONINFOW = zeroed();
            ver.dwOSVersionInfoSize = size_of::<OSVERSIONINFOW>() as u32;
            GetVersionExW(&mut ver);
            ver.dwBuildNumber
        };
        let effects = if self.runtime.is_some() {
            UISettings::new()
                .and_then(|s| s.AdvancedEffectsEnabled())
                .map(|v| v.to_string())
                .unwrap_or_else(|_| "unknown".into())
        } else {
            "unknown".to_owned()
        };
        let text=format!(
            "Thermo / GaussianBlur 1\r\nWindows build: {build}\r\nAdvancedEffectsEnabled: {effects}\r\nTransparency: {}%\r\nBlur: {:?}\r\nSigma: {}\r\nBackend: {}\r\nLayer: {placement}\r\n",
            req.transparency,req.level,req.level.sigma(req.transparency),self.status);
        let _ = fs::create_dir_all(&dir).and_then(|_| fs::write(dir.join("blur-status.txt"), text));
    }

    pub(super) unsafe fn follow(&mut self, widget: HWND) {
        let Some(layer) = self.layer.as_ref() else {
            if self
                .request
                .is_some_and(|r| r.level.sigma(r.transparency) > 0.)
            {
                self.write_status("unavailable");
            }
            return;
        };
        let hwnd = layer.window.0;
        let mut rect: RECT = zeroed();
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(
            WinHwnd(widget),
            DWMWA_CLOAKED,
            (&mut cloaked as *mut u32).cast(),
            4,
        );
        if IsWindowVisible(widget) == 0 || IsIconic(widget) != 0 || cloaked != 0 {
            if IsWindowVisible(hwnd) != 0 {
                ShowWindow(hwnd, SW_HIDE);
            }
            self.write_status("widget hidden");
            return;
        }
        if GetWindowRect(widget, &mut rect) == 0 {
            let err = last_error("GetWindowRect");
            ShowWindow(hwnd, SW_HIDE);
            self.write_status(&err);
            return;
        }
        let mut old: RECT = zeroed();
        let matches = IsWindowVisible(hwnd) != 0
            && GetWindow(widget, GW_HWNDNEXT) == hwnd
            && GetWindowRect(hwnd, &mut old) != 0
            && (old.left, old.top, old.right, old.bottom)
                == (rect.left, rect.top, rect.right, rect.bottom);
        if !matches
            && SetWindowPos(
                hwnd,
                widget,
                rect.left,
                rect.top,
                rect.right - rect.left,
                rect.bottom - rect.top,
                SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW,
            ) == 0
        {
            let err = last_error("SetWindowPos");
            ShowWindow(hwnd, SW_HIDE);
            self.write_status(&err);
            return;
        }
        if GetWindow(widget, GW_HWNDNEXT) == hwnd {
            self.write_status("behind widget");
        } else {
            self.write_status("unexpected Z order");
        }
    }
}
