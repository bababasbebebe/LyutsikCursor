//! Integration bench. Only a private RegLoadAppKey file is writable.
//! ULW timings use a hidden pet window. The separate desktop_seams test
//! reads the pointer inside the guarded foreground window of gait_seams.py.
use super::settings::Hive;
use super::*;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
use windows_sys::Win32::System::{ProcessStatus::*, Registry::*};
use windows_sys::Win32::UI::Controls::TBM_SETPOS;

static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);
struct Meter;
unsafe impl GlobalAlloc for Meter {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        System.alloc(l)
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        System.dealloc(p, l)
    }
}
#[global_allocator]
static HEAP: Meter = Meter;

impl Hive {
    fn fresh_path() -> std::path::PathBuf {
        let file = std::env::current_dir().unwrap().join(format!(
            "target/prefs-{}-{}.hiv",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        assert!(!file.exists());
        file
    }
    fn open() -> Self {
        Self::at(&Self::fresh_path())
    }
    fn at(file: &std::path::Path) -> Self {
        assert_eq!(
            file.parent().unwrap(),
            std::env::current_dir().unwrap().join("target")
        );
        assert_eq!(file.extension().unwrap(), "hiv");
        Self::load(file).expect("RegLoadAppKeyW")
    }
    fn put(&self, name: PCWSTR, value: u32) {
        assert_eq!(
            unsafe {
                RegSetKeyValueW(
                    self.0,
                    w!("Software\\LyutsikLite"),
                    name,
                    REG_DWORD,
                    (&value as *const u32).cast(),
                    4,
                )
            },
            ERROR_SUCCESS
        );
    }
}
fn stats() -> (u32, usize, usize) {
    unsafe {
        GdiFlush();
        let process = GetCurrentProcess();
        let len = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        let mut info = PROCESS_MEMORY_COUNTERS_EX {
            cb: len,
            ..Default::default()
        };
        assert_ne!(
            K32GetProcessMemoryInfo(
                process,
                (&mut info as *mut PROCESS_MEMORY_COUNTERS_EX).cast(),
                len
            ),
            0
        );
        (
            GetGuiResources(process, GR_GDIOBJECTS),
            info.PrivateUsage,
            info.WorkingSetSize,
        )
    }
}

unsafe fn drain(app: &mut App) {
    let mut m = MSG::default();
    while PeekMessageW(&mut m, null_mut(), 0, 0, PM_REMOVE) != 0 {
        app.dispatch(&m)
    }
}
unsafe fn resize(app: &mut App, value: u32) {
    let hwnd = app.panel.window;
    let slider = GetDlgItem(hwnd, panel::SLIDER as i32);
    SendMessageW(slider, TBM_SETPOS, 1, value as isize);
    SendMessageW(hwnd, WM_HSCROLL, 0, slider as LPARAM);
    drain(app);
    assert_eq!(app.settings.size, value);
}
unsafe fn click(app: &mut App, id: usize) {
    SendMessageW(GetDlgItem(app.panel.window, id as i32), BM_CLICK, 0, 0);
    drain(app)
}

#[test]
#[ignore = "Interactive desktop, app-private registry file and five process starts"]
fn desktop_restarts() {
    const HIVE: &str = "LYUTSIK_TEST_HIVE";
    const STEP: &str = "LYUTSIK_TEST_STEP";
    let Some(file) = std::env::var_os(HIVE) else {
        let file = Hive::fresh_path();
        let mut widths = Vec::new();
        for i in 0..5 {
            let result = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--ignored",
                    "--nocapture",
                    "--exact",
                    "platform::windows::tests::desktop_restarts",
                ])
                .env(HIVE, &file)
                .env(STEP, i.to_string())
                .output()
                .unwrap();
            let text = String::from_utf8_lossy(&result.stdout);
            assert!(
                result.status.success(),
                "{} {}",
                text,
                String::from_utf8_lossy(&result.stderr)
            );
            let report = text
                .lines()
                .find(|line| line.starts_with("restart "))
                .unwrap();
            println!("{report}");
            widths.push(
                report
                    .split_whitespace()
                    .last()
                    .unwrap()
                    .parse::<i32>()
                    .unwrap(),
            );
        }
        assert_eq!(widths[0], widths[2]);
        assert!(widths[1] > 0 && widths[1] < widths[2] && widths[2] < widths[3] && widths[4] == 0);
        assert!((widths[3] - 3 * widths[1]).abs() <= 2);
        return;
    };
    let i: usize = std::env::var(STEP).unwrap().parse().unwrap();
    let key = Hive::at(std::path::Path::new(&file));
    let size = [85, 50, 85, 150, 150][i];
    unsafe {
        let mut point = POINT::default();
        assert_ne!(GetCursorPos(&mut point), 0, "desktop required");
        let mut app = App::create(key.0, BENCH).expect("App::create");
        let panel = app.panel.window;
        assert!(!app.settings.startup && app.icon_ok);
        assert_eq!(app.settings.enabled, i != 4);
        assert_eq!(app.panel.size(), size);
        assert_eq!(IsWindowVisible(panel), 0);
        if app.settings.enabled {
            app.overlay.tick(app.now(), size, &mut app.mouse);
        }
        let width = app.overlay.visible_width();
        assert_eq!(width > 0, i != 4);
        assert_eq!(IsWindowVisible(panel), 0);
        // Use the ordinary control handlers, never a write to HKCU.
        ShowWindow(panel, SW_SHOWNOACTIVATE);
        drain(&mut app);
        if i < 3 {
            resize(&mut app, [50, 85, 150][i]);
        } else {
            click(&mut app, panel::ENABLE);
        }
        click(&mut app, panel::DONE);
        assert_eq!(IsWindowVisible(panel), 0);
        println!(
            "restart {i} enabled={} startup=0 size={size} tray=1 panel_hidden=1 width {width}",
            i != 4
        );
    }
}

#[test]
#[ignore = "Interactive desktop, guarded real cursor path from tools/gait_seams.py"]
fn desktop_seams() {
    use lyutsik::{
        animation::Act,
        model::Model,
        render::{Canvas, GROUND_Y},
    };
    let hive = Hive::open();
    unsafe {
        let host = FindWindowW(w!("LyutsikRust.TestWalk"), null());
        assert!(!host.is_null());
        let mut app = App::create(hive.0, BENCH).expect("App::create");
        let canvas = Canvas::for_model(&Model::new(app.profile.shape));
        let mut crossings = 0;
        let mut frames = 0;
        let mut was_right = false;
        let mut previous: Option<(f32, f32, f64)> = None;
        let mut end = 8.;
        let mut worst = 0_f32;
        while app.now() < end {
            drain(&mut app);
            assert_eq!(GetForegroundWindow(), host);
            let now = app.now();
            let (p, mut screen) = app.overlay.cursor(now, 85).expect("visible desktop");
            // Only the two rectangles and secondary DPI are supplied by the
            // fixture. Keep the actual pointer, Raw Input, clock, HWND and DIB.
            let middle = (screen.left + screen.right) / 2;
            let right = p.x >= middle;
            let mixed = p.y >= (screen.top + screen.bottom) / 2;
            if right {
                screen.left = middle;
                if mixed {
                    screen.scale = if screen.scale < 1.6 { 1.70 } else { 0.85 };
                }
            } else {
                screen.right = middle;
            }
            let (period, act) = app.overlay.advance(now, p, screen, &mut app.mouse);
            assert!(period < 0.1 && matches!(act, Act::Idle | Act::Walk | Act::Run));
            let width = app.overlay.visible_width();
            assert_eq!(width, canvas.dimensions(screen.scale).0 as i32);
            let m = app.overlay.motion();
            if let Some((x, y, t)) = previous {
                let delta = (m.x - x).hypot((m.y - y) / GROUND_Y) / (m.length * screen.scale);
                assert!(
                    delta <= 5.61 * (now - t) as f32 + 0.001,
                    "body discontinuity {delta}"
                );
                worst = worst.max(delta);
            }
            if right != was_right {
                assert_eq!(mixed, crossings >= 2);
                assert!(m.gait.active && !matches!(act, Act::Idle));
                println!("cross t={now:.4} right={right} mixed={mixed} k={:.4} width={width} act={act:?} speed={:.4}", screen.scale,m.speed());
                crossings += 1;
                if crossings == 4 {
                    end = now + 0.65;
                }
            }
            was_right = right;
            previous = Some((m.x, m.y, now));
            frames += 1;
            std::thread::sleep(std::time::Duration::from_millis(8));
        }
        assert_eq!(crossings, 4);
        println!("{} {frames} frames, {crossings} logical crossings, max ground step {worst:.5}L, focus retained, only locomotion and idle",app.profile.name);
    }
}

#[test]
#[ignore = "Run explicitly with --release on an isolated Windows test desktop"]
fn private_hive_and_layered_window() {
    let hive = Hive::open();
    let exe = std::env::current_exe().unwrap();
    let load = || Settings::load(hive.0, &exe);
    let initial = load();
    assert!(initial.enabled && !initial.startup && initial.size == 85);
    hive.put(w!("Enabled"), 0);
    hive.put(w!("Size"), 113);
    let mut app = unsafe { App::create(hive.0, BENCH) }.expect("Win32 startup");
    assert!(!app.settings.enabled && app.panel.size() == 113);
    println!("private file: defaults 1/0/85, Lite import 0/0/113");
    unsafe {
        let hwnd = app.panel.window;
        assert_eq!(IsWindowVisible(hwnd), 0);
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        click(&mut app, panel::ENABLE);
        assert!(load().enabled);
        for size in [50, 85, 150, 85] {
            resize(&mut app, size);
            assert_eq!(load().size, size);
            assert!(app.overlay.trial(0, size as f32 / 100.));
        }
        click(&mut app, panel::LOGIN);
        assert!(load().startup);
        let other = Settings::load(hive.0, std::path::Path::new(r"C:\Другая копия\Люцик.exe"));
        assert!(!other.startup);
        click(&mut app, panel::LOGIN);
        assert!(!load().startup);
        click(&mut app, panel::ENABLE);
        assert!(!load().enabled);
        click(&mut app, panel::ENABLE);
        assert!(load().enabled);
        click(&mut app, panel::DONE);
        assert_eq!(IsWindowVisible(hwnd), 0);
        println!("native controls: 50/85/150/85 reloaded, startup on/off, visibility off/on, Done");
        let cycle = |app: &mut App, i: usize| {
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            resize(app, [50, 150, 85][i % 3]);
            assert!(app.overlay.trial(0, app.settings.size as f32 / 100.));
            UpdateWindow(hwnd);
            click(app, panel::DONE);
            assert_eq!(IsWindowVisible(hwnd), 0);
        };
        for i in 0..15 {
            cycle(&mut app, i)
        }
        let before = stats();
        for i in 0..100 {
            cycle(&mut app, i);
        }
        resize(&mut app, 85);
        assert!(app.overlay.trial(0, 0.85));
        let after = stats();
        println!(
            "100 cycles GDI {} -> {}, private {} -> {}, WS {} -> {} bytes",
            before.0, after.0, before.1, after.1, before.2, after.2
        );
        assert!(after.0.abs_diff(before.0) <= 2);
        assert!(after.1 <= before.1 + 2 * 1024 * 1024);
    }
    for scale in [0.85, 1.275, 1.5, 3., 4.5] {
        app.reset();
        for n in 0..60 {
            assert!(app.overlay.trial(n, scale));
        }
        let mut times = [0f64; 360];
        let count = ALLOCATIONS.load(Ordering::Relaxed);
        for (i, t) in times.iter_mut().enumerate() {
            let start = Instant::now();
            assert!(app.overlay.trial(i + 60, scale));
            *t = start.elapsed().as_secs_f64() * 1000.;
        }
        let alloc = ALLOCATIONS.load(Ordering::Relaxed) - count;
        times.sort_unstable_by(f64::total_cmp);
        let (gdi, private, ws) = stats();
        println!("hidden ULW scale={scale} p50={:.4} p95={:.4} p99={:.4} max={:.4} ms mean={:.4} ms alloc={alloc} GDI={gdi} private={private} WS={ws}",
            times[179],times[341],times[356],times[359],times.iter().sum::<f64>()/360.);
        assert_eq!(alloc, 0);
    }
}
