use super::*;
use lyutsik::input::{Button, Clicks};
use windows_sys::Win32::UI::Input::{KeyboardAndMouse::*, *};

#[derive(Default)]
pub struct Mouse {
    raw: bool,
    previous: Option<[bool; 3]>,
    pub clicks: Clicks,
}
impl Mouse {
    pub fn enable(&mut self, window: HWND) {
        if !self.raw {
            self.raw = register(window, RIDEV_INPUTSINK)
        }
        self.reset();
    }
    pub fn reset(&mut self) {
        self.previous = None;
        self.clicks.take();
    }
    pub fn disable(&mut self) {
        if self.raw {
            register(null_mut(), RIDEV_REMOVE);
        }
        self.raw = false;
        self.reset()
    }
    /// Fallback for environments where the input sink cannot be registered.
    pub fn poll(&mut self) -> Option<Button> {
        if !self.raw {
            let state = [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON]
                .map(|key| unsafe { GetAsyncKeyState(key as i32) < 0 });
            self.sample(state);
        }
        self.clicks.take()
    }

    fn sample(&mut self, state: [bool; 3]) {
        if let Some(old) = self.previous.replace(state) {
            for (i, b) in [Button::Left, Button::Right, Button::Middle]
                .into_iter()
                .enumerate()
            {
                if state[i] && !old[i] {
                    self.clicks.down(b);
                }
            }
        }
    }

    // Raw Input wakes the event loop even during sleep. Without it, avoid
    // leaving a quarter-second gap in which a complete click can be lost.
    pub fn deadline(&self, animation_period: f64) -> f64 {
        if self.raw {
            animation_period
        } else {
            animation_period.min(1. / 60.)
        }
    }
    pub fn packet(&mut self, lp: LPARAM) -> bool {
        if !self.raw {
            return false;
        }
        // Aligned storage, mouse only. Refuse partial packets and oversized HID reports.
        let mut packet = RAWINPUT::default();
        let mut bytes = size_of::<RAWINPUT>() as u32;
        let header = size_of::<RAWINPUTHEADER>() as u32;
        let n = unsafe {
            GetRawInputData(
                lp as HRAWINPUT,
                RID_INPUT,
                (&mut packet as *mut RAWINPUT).cast(),
                &mut bytes,
                header,
            )
        };
        if n != size_of::<RAWINPUT>() as u32
            || packet.header.dwSize != n
            || packet.header.dwType != RIM_TYPEMOUSE
        {
            return false;
        }
        let flags = unsafe { packet.data.mouse.Anonymous.Anonymous.usButtonFlags } as u32;
        for (down, button) in [
            (RI_MOUSE_LEFT_BUTTON_DOWN, Button::Left),
            (RI_MOUSE_RIGHT_BUTTON_DOWN, Button::Right),
            (RI_MOUSE_MIDDLE_BUTTON_DOWN, Button::Middle),
        ] {
            if flags & down != 0 {
                self.clicks.down(button)
            }
        }
        true
    }
}
impl Drop for Mouse {
    fn drop(&mut self) {
        if self.raw {
            register(null_mut(), RIDEV_REMOVE);
        }
    }
}
fn register(hwnd: HWND, flags: u32) -> bool {
    let device = RAWINPUTDEVICE {
        usUsagePage: 1,
        usUsage: 2,
        dwFlags: flags,
        hwndTarget: hwnd,
    };
    unsafe { RegisterRawInputDevices(&device, 1, size_of::<RAWINPUTDEVICE>() as u32) != 0 }
}

#[test]
fn polling_fallback_suppresses_held_buttons_and_resets() {
    let mut m = Mouse::default();
    assert_eq!(m.deadline(0.25), 1. / 60.);
    for (i, b) in [Button::Left, Button::Right, Button::Middle]
        .into_iter()
        .enumerate()
    {
        let mut down = [false; 3];
        down[i] = true;
        m.reset();
        m.sample(down);
        assert_eq!(m.clicks.take(), None);
        m.sample([false; 3]);
        m.sample(down);
        assert_eq!(m.clicks.take(), Some(b));
        m.sample(down);
        assert_eq!(m.clicks.take(), None);
        m.sample([false; 3]);
        m.sample(down);
        m.reset();
        assert_eq!(m.clicks.take(), None);
    }
}
