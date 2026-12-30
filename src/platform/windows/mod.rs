//! One owner and one message pump. Win32 callbacks never borrow the simulation.
mod background;
mod mouse;
mod overlay;
mod panel;
mod settings;
mod surface;
#[cfg(test)]
mod tests;
mod text;
mod trail;
mod tray;

use lyutsik::profile::Profile;
use mouse::Mouse;
use overlay::Overlay;
use panel::Panel;
use settings::Settings;
use std::{
    mem::{size_of, size_of_val},
    ptr::{null, null_mut},
    sync::OnceLock,
    time::Instant,
};
use tray::Tray;
use windows_sys::{
    core::{w, PCWSTR},
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::{LibraryLoader::GetModuleHandleW, Threading::*},
        UI::{
            Controls::{
                InitCommonControlsEx, ICC_BAR_CLASSES, ICC_STANDARD_CLASSES, INITCOMMONCONTROLSEX,
            },
            HiDpi::*,
            WindowsAndMessaging::*,
        },
    },
};

#[derive(Clone, Copy)]
struct Instance {
    mutex: PCWSTR,
    panel: PCWSTR,
    pet: PCWSTR,
}
const NORMAL: Instance = Instance {
    mutex: w!("Local\\LyutsikRust.1"),
    panel: w!("LyutsikRust.Settings.1"),
    pet: w!("LyutsikRust.Pet.1"),
};
const BENCH: Instance = Instance {
    mutex: w!("Local\\LyutsikRust.Test.1"),
    panel: w!("LyutsikRust.Test.Settings.1"),
    pet: w!("LyutsikRust.Test.Pet.1"),
};
const TRAY: u32 = WM_APP + 1;
const SHOW: u32 = WM_APP + 2;
const COMMAND: u32 = WM_APP + 3;
const LAYOUT: u32 = WM_APP + 4;
const ADD_ICON: u32 = WM_APP + 5;
static TASKBAR: OnceLock<u32> = OnceLock::new();

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn warning(parent: HWND, s: &str) {
    unsafe {
        MessageBoxW(parent, wide(s).as_ptr(), w!("Люцик"), MB_ICONWARNING);
    }
}

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
unsafe fn notify_running(panel: PCWSTR) {
    for _ in 0..60 {
        let hwnd = FindWindowW(panel, null());
        if !hwnd.is_null() {
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            AllowSetForegroundWindow(pid);
            PostMessageW(hwnd, SHOW, 0, 0);
            return;
        }
        Sleep(35);
    }
}

struct App {
    // Drop notification and input registrations while the panel still exists.
    tray: Tray,
    mouse: Mouse,
    overlay: Overlay,
    panel: Panel,
    profile: Profile,
    settings: Settings,
    timer: Handle,
    epoch: Instant,
    due: f64,
    last_frame: f64,
    icon_ok: bool,
    retry_icon: f64,
}

impl App {
    unsafe fn create(
        root: windows_sys::Win32::System::Registry::HKEY,
        names: Instance,
    ) -> Option<Self> {
        // No editable text in our windows. Avoid starting input method UI on
        // this thread. Other applications and their input methods are untouched.
        windows_sys::Win32::UI::Input::Ime::ImmDisableIME(0);
        let exe = std::env::current_exe().ok()?;
        let (profile, error) = Profile::load_next_to(&exe);
        let settings = Settings::load(root, &exe);
        let instance = GetModuleHandleW(null());
        let icon = LoadIconW(instance, 1usize as PCWSTR);
        let init = INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_BAR_CLASSES | ICC_STANDARD_CLASSES,
        };
        if InitCommonControlsEx(&init) == 0 {
            return None;
        }
        TASKBAR.get_or_init(|| RegisterWindowMessageW(w!("TaskbarCreated")));
        for (name, proc) in [
            (
                names.panel,
                Some(panel::proc as unsafe extern "system" fn(_, _, _, _) -> _),
            ),
            (
                names.pet,
                Some(if names.pet == BENCH.pet {
                    overlay::test_proc
                } else {
                    overlay::proc
                } as unsafe extern "system" fn(_, _, _, _) -> _),
            ),
        ] {
            let class = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: proc,
                hInstance: instance,
                hIcon: icon,
                hIconSm: icon,
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                lpszClassName: name,
                ..Default::default()
            };
            if RegisterClassExW(&class) == 0 {
                return None;
            }
        }
        let mut timer = CreateWaitableTimerExW(
            null(),
            null(),
            CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
            TIMER_ALL_ACCESS,
        );
        if timer.is_null() {
            timer = CreateWaitableTimerW(null(), 0, null())
        }
        if timer.is_null() {
            return None;
        }
        let timer = Handle(timer);
        let pet = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            names.pet,
            w!(""),
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if pet.is_null() {
            return None;
        }
        let overlay = Overlay::new(pet, &profile);
        let mut panel = Panel::create(instance, names.panel, &profile, error.as_deref())?;
        panel.layout(&profile, &settings, true);
        let tray = Tray::new(panel.window, icon, &profile.name);
        let icon_ok = tray.add();
        let mut mouse = Mouse::default();
        if settings.enabled {
            mouse.enable(panel.window)
        }
        Some(Self {
            tray,
            mouse,
            overlay,
            panel,
            profile,
            settings,
            timer,
            epoch: Instant::now(),
            due: 0.,
            last_frame: -1.,
            icon_ok,
            retry_icon: 2.,
        })
    }

    fn now(&self) -> f64 {
        self.epoch.elapsed().as_secs_f64()
    }
    fn reset(&mut self) {
        self.overlay.reset(&mut self.mouse, &self.profile);
        self.due = 0.;
        self.last_frame = -1.;
    }

    fn command(&mut self, id: usize) {
        let mut success = true;
        match id {
            panel::ENABLE => {
                success = self.settings.set_enabled(!self.settings.enabled);
                if success {
                    self.reset();
                    if self.settings.enabled {
                        self.mouse.enable(self.panel.window)
                    } else {
                        self.mouse.disable();
                        unsafe {
                            CancelWaitableTimer(self.timer.0);
                        }
                    }
                    self.panel.header(&self.profile, &self.settings);
                }
            }
            panel::LOGIN => self.settings.change_startup(self.panel.window),
            panel::SLIDER => {
                let size = self.panel.size();
                if size == self.settings.size {
                    return;
                }
                success = self.settings.set_size(size);
                if success {
                    self.reset();
                }
            }
            panel::OPEN => self.panel.show(),
            panel::EXIT => unsafe { PostQuitMessage(0) },
            _ => return,
        }
        if !success {
            warning(self.panel.window, "Windows не удалось сохранить настройку.")
        }
        self.panel.sync(&self.settings);
    }

    unsafe fn dispatch(&mut self, msg: &MSG) {
        if msg.hwnd == self.panel.window {
            match msg.message {
                SHOW => {
                    self.panel.show();
                    return;
                }
                COMMAND => {
                    self.command(msg.wParam);
                    return;
                }
                LAYOUT => {
                    self.panel.layout(&self.profile, &self.settings, false);
                    self.reset();
                    return;
                }
                ADD_ICON => {
                    self.icon_ok = self.tray.add();
                    self.retry_icon = self.now() + 2.;
                    return;
                }
                TRAY => {
                    match msg.lParam as u32 {
                        WM_LBUTTONUP | WM_LBUTTONDBLCLK => self.panel.show(),
                        WM_RBUTTONUP | WM_CONTEXTMENU => self.tray.menu(),
                        _ => {}
                    }
                    return;
                }
                WM_INPUT if self.settings.enabled => {
                    if self.mouse.packet(msg) {
                        self.due = self.due.min(self.last_frame + 1. / 60.);
                    }
                    // DefWindowProc must still release foreground raw input.
                    DefWindowProcW(msg.hwnd, msg.message, msg.wParam, msg.lParam);
                    return;
                }
                _ => {}
            }
        }
        if IsWindowVisible(self.panel.window) != 0 && IsDialogMessageW(self.panel.window, msg) != 0
        {
            return;
        }
        TranslateMessage(msg);
        DispatchMessageW(msg);
    }

    unsafe fn pump(&mut self) -> bool {
        let mut armed = None;
        loop {
            let mut msg = MSG::default();
            // Always return to the clock, even with a high-polling-rate mouse.
            for _ in 0..64 {
                if PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) == 0 {
                    break;
                }
                if msg.message == WM_QUIT {
                    return true;
                }
                self.dispatch(&msg);
            }
            let now = self.now();
            if !self.icon_ok && now >= self.retry_icon {
                self.icon_ok = self.tray.add();
                self.retry_icon = now + 10.;
            }
            let enabled = self.settings.enabled;
            if enabled && now >= self.due {
                let period = self.overlay.tick(now, self.settings.size, &mut self.mouse);
                self.last_frame = now;
                // Keep the cadence, skipping stale deadlines after long pauses.
                self.due = if now - self.due >= period {
                    now + period
                } else {
                    self.due + period
                };
            }
            if enabled && armed != Some(self.due) {
                let ticks = -(((self.due - self.now()) * 10_000_000.) as i64).max(1);
                if SetWaitableTimer(self.timer.0, &ticks, 0, None, null(), 0) == 0 {
                    return false;
                }
                armed = Some(self.due);
            } else if !enabled {
                armed = None
            }
            let timeout = if !self.icon_ok && self.retry_icon < 25. {
                ((self.retry_icon - self.now()).max(0.001) * 1000.).ceil() as u32
            } else {
                INFINITE
            };
            let event = MsgWaitForMultipleObjectsEx(
                enabled as u32,
                &self.timer.0,
                timeout,
                QS_ALLINPUT,
                MWMO_INPUTAVAILABLE,
            );
            if event == WAIT_FAILED {
                return false;
            }
            if enabled && event == WAIT_OBJECT_0 {
                armed = None
            }
        }
    }
}

pub fn run(startup: bool, test_hive: Option<&std::path::Path>) -> bool {
    unsafe {
        let names = if test_hive.is_some() { BENCH } else { NORMAL };
        let object = CreateMutexW(null(), 0, names.mutex);
        if object.is_null() {
            return false;
        }
        let _instance = Handle(object);
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if !startup {
                notify_running(names.panel)
            }
            return true;
        }
        let private;
        let root = if let Some(path) = test_hive {
            let Some(hive) = settings::Hive::load(path) else {
                eprintln!("Не удалось открыть тестовый файл реестра.");
                return false;
            };
            private = hive;
            private.0
        } else {
            windows_sys::Win32::System::Registry::HKEY_CURRENT_USER
        };
        let Some(mut app) = App::create(root, names) else {
            if !startup {
                warning(
                    null_mut(),
                    "Не удалось запустить Люцика. Проверьте доступ к рабочему столу.",
                )
            }
            return false;
        };
        if let Some(path) = test_hive {
            app.mouse.test_trace(path);
        }
        app.pump()
    }
}
