//! The same two DWORD values and quoted startup command as Lyutsik Lite.
//! Merely launching the program never writes preferences or changes startup.
use super::*;
use std::os::windows::ffi::OsStrExt;
use windows_sys::Win32::System::Registry::*;

const OPTIONS: PCWSTR = w!("Software\\LyutsikLite");
const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const ENTRY: PCWSTR = w!("LyutsikLite");
const ENABLED: PCWSTR = w!("Enabled");
const SIZE: PCWSTR = w!("Size");

// RegLoadAppKey opens an application-private registry file. Never fall back
// to HKCU on a failed test launch, even for an unreadable or locked hive.
pub(super) struct Hive(pub(super) HKEY);
impl Hive {
    pub(super) fn load(file: &std::path::Path) -> Option<Self> {
        let path: Vec<u16> = file.as_os_str().encode_wide().chain([0]).collect();
        let mut key = null_mut();
        let status = unsafe {
            RegLoadAppKeyW(
                path.as_ptr(),
                &mut key,
                KEY_ALL_ACCESS,
                REG_PROCESS_APPKEY,
                0,
            )
        };
        if status != ERROR_SUCCESS || key.is_null() || key == HKEY_CURRENT_USER {
            None
        } else {
            Some(Self(key))
        }
    }
}
impl Drop for Hive {
    fn drop(&mut self) {
        unsafe {
            RegCloseKey(self.0);
        }
    }
}

pub struct Settings {
    root: HKEY,
    pub enabled: bool,
    pub size: u32,
    pub startup: bool,
    command: Vec<u16>,
}
fn read(root: HKEY, name: PCWSTR, default: u32) -> u32 {
    let mut value = 0u32;
    let mut bytes = 4;
    let status = unsafe {
        RegGetValueW(
            root,
            OPTIONS,
            name,
            RRF_RT_REG_DWORD,
            null_mut(),
            (&mut value as *mut u32).cast(),
            &mut bytes,
        )
    };
    if status == ERROR_SUCCESS {
        value
    } else {
        default
    }
}
fn write(root: HKEY, name: PCWSTR, value: u32) -> bool {
    unsafe {
        RegSetKeyValueW(
            root,
            OPTIONS,
            name,
            REG_DWORD,
            (&value as *const u32).cast(),
            4,
        ) == ERROR_SUCCESS
    }
}

impl Settings {
    pub fn load(root: HKEY, exe: &std::path::Path) -> Self {
        let command = std::iter::once(b'"' as u16)
            .chain(exe.as_os_str().encode_wide())
            .chain("\" --startup\0".encode_utf16())
            .collect();
        let mut result = Self {
            root,
            enabled: read(root, ENABLED, 1) != 0,
            size: read(root, SIZE, 85).clamp(50, 150),
            startup: false,
            command,
        };
        result.startup = result.registered();
        result
    }
    pub fn set_enabled(&mut self, enabled: bool) -> bool {
        if !write(self.root, ENABLED, enabled as u32) {
            return false;
        }
        self.enabled = enabled;
        true
    }
    pub fn set_size(&mut self, value: u32) -> bool {
        let size = value.clamp(50, 150);
        if self.size != size && !write(self.root, SIZE, size) {
            return false;
        }
        self.size = size;
        true
    }
    fn registered(&self) -> bool {
        let mut data = [0u16; 1024];
        let mut bytes = size_of_val(&data) as u32;
        let status = unsafe {
            RegGetValueW(
                self.root,
                RUN,
                ENTRY,
                RRF_RT_REG_SZ,
                null_mut(),
                data.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        status == ERROR_SUCCESS
            && bytes as usize == self.command.len() * 2
            && String::from_utf16_lossy(&data[..self.command.len()]).to_lowercase()
                == String::from_utf16_lossy(&self.command).to_lowercase()
    }
    pub fn change_startup(&mut self, parent: HWND) {
        let enable = !self.startup;
        unsafe {
            if enable {
                if self.command.len() > 261 {
                    warning(
                        parent,
                        "Для автозапуска перенесите программу в папку с более коротким путём.",
                    );
                    return;
                }
                let mut bytes = 0;
                let status = RegGetValueW(
                    self.root,
                    RUN,
                    ENTRY,
                    RRF_RT_ANY,
                    null_mut(),
                    null_mut(),
                    &mut bytes,
                );
                if status != ERROR_FILE_NOT_FOUND && status != ERROR_SUCCESS {
                    warning(parent,"Не удалось проверить существующую запись автозапуска. Запись оставлена без изменений.");
                    return;
                }
                if status == ERROR_SUCCESS
                    && !self.registered()
                    && MessageBoxW(
                        parent,
                        w!("В автозапуске уже есть другая копия Люцика. Заменить её этой?"),
                        w!("Автозапуск"),
                        MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
                    ) != IDYES
                {
                    return;
                }
                RegSetKeyValueW(
                    self.root,
                    RUN,
                    ENTRY,
                    REG_SZ,
                    self.command.as_ptr().cast(),
                    (self.command.len() * 2) as u32,
                );
            } else if self.registered() {
                RegDeleteKeyValueW(self.root, RUN, ENTRY);
            }
            self.startup = self.registered();
            if self.startup != enable {
                warning(
                    parent,
                    "Не удалось изменить автозапуск. Проверьте разрешения Windows.",
                )
            }
        }
    }
}
