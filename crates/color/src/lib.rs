//! ألوان الشاشة عبر Gamma Ramp. تؤثر على الشاشة الرئيسية كلها، لا على اللعبة وحدها.
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::PathBuf;

pub type Ramp = [[u16; 256]; 3];

#[derive(Serialize, Deserialize, Clone)]
pub struct Profile {
    pub name: String,
    pub exe: String,
    pub brightness: f64,
    pub contrast: f64,
    pub gamma: f64,
    pub red: f64,
    pub green: f64,
    pub blue: f64,
}

/// القيم محصورة حتى لا تصبح الشاشة غير مقروءة.
pub fn ramp(p: &Profile) -> Ramp {
    let gamma = p.gamma.clamp(0.8, 1.4);
    let contrast = p.contrast.clamp(0.8, 1.2);
    let brightness = p.brightness.clamp(-0.1, 0.1);
    let mut out = [[0u16; 256]; 3];
    for (channel, gain) in [p.red, p.green, p.blue].into_iter().enumerate() {
        for (i, value) in out[channel].iter_mut().enumerate() {
            let x = (i as f64 / 255.0).powf(1.0 / gamma);
            let y = ((x - 0.5) * contrast + 0.5 + brightness) * gain.clamp(0.8, 1.0);
            *value = (y.clamp(0.0, 1.0) * 65535.0).round() as u16;
        }
    }
    out
}

#[cfg(windows)]
pub mod screen {
    use super::Ramp;
    #[repr(C)]
    struct DisplayDevice {
        size: u32,
        name: [u16; 32],
        description: [u16; 128],
        flags: u32,
        id: [u16; 128],
        key: [u16; 128],
    }
    #[link(name = "user32")]
    extern "system" {
        fn EnumDisplayDevicesW(device: *const u16, index: u32, out: *mut DisplayDevice, flags: u32) -> i32;
    }
    #[link(name = "gdi32")]
    extern "system" {
        fn CreateDCW(driver: *const u16, device: *const u16, port: *const u16, mode: *const u8) -> isize;
        fn DeleteDC(dc: isize) -> i32;
        fn GetDeviceCaps(dc: isize, index: i32) -> i32;
        fn GetDeviceGammaRamp(dc: isize, ramp: *mut Ramp) -> i32;
        fn SetDeviceGammaRamp(dc: isize, ramp: *const Ramp) -> i32;
    }
    /// يعمل على الشاشة الرئيسية باسم جهازها.
    fn with_dc<T>(work: impl FnOnce(isize) -> T) -> Result<T, String> {
        let driver: Vec<u16> = "DISPLAY\0".encode_utf16().collect();
        for index in 0.. {
            let mut d: DisplayDevice = unsafe { std::mem::zeroed() };
            d.size = std::mem::size_of::<DisplayDevice>() as u32;
            if unsafe { EnumDisplayDevicesW(std::ptr::null(), index, &mut d, 0) } == 0 {
                break;
            }
            if d.flags & 4 == 0 {
                continue;
            }
            let dc = unsafe { CreateDCW(driver.as_ptr(), d.name.as_ptr(), std::ptr::null(), std::ptr::null()) };
            if dc == 0 {
                break;
            }
            let result = work(dc);
            unsafe { DeleteDC(dc) };
            return Ok(result);
        }
        Err("primary display not found".into())
    }
    fn reason(what: &str) -> String {
        let error = std::io::Error::last_os_error();
        // COLORMGMTCAPS = 121 و CM_GAMMA_RAMP = 2
        let supported = with_dc(|dc| unsafe { GetDeviceCaps(dc, 121) } & 2 != 0).unwrap_or(false);
        format!("{what} (gamma support reported: {supported}, {error}). Check that HDR is off.")
    }
    pub fn read() -> Result<Ramp, String> {
        let mut ramp = [[0u16; 256]; 3];
        if with_dc(|dc| unsafe { GetDeviceGammaRamp(dc, &mut ramp) })? == 0 {
            return Err(reason("this display does not allow reading gamma"));
        }
        Ok(ramp)
    }
    pub fn write(ramp: &Ramp) -> Result<(), String> {
        if with_dc(|dc| unsafe { SetDeviceGammaRamp(dc, ramp) })? == 0 {
            return Err(reason("the display or driver rejected these colors"));
        }
        Ok(())
    }
}

#[cfg(not(windows))]
pub mod screen {
    use super::Ramp;
    pub fn read() -> Result<Ramp, String> { Err("Windows only".into()) }
    pub fn write(_: &Ramp) -> Result<(), String> { Err("Windows only".into()) }
}

pub struct Engine {
    pub profiles: Vec<Profile>,
    pub active: Option<String>,
    pub status: String,
    manual: bool,
    paused: bool,
    folder: PathBuf,
}

impl Engine {
    pub fn load() -> Self {
        let base = std::env::var_os("APPDATA").map_or_else(std::env::temp_dir, PathBuf::from);
        let folder = base.join("PCControlCenter");
        let profiles = std::fs::read(folder.join("color_profiles.json")).ok()
            .and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let mut engine = Self { profiles, active: None, status: String::new(), manual: false, paused: false, folder };
        // إن أغلق البرنامج فجأة سابقا نعيد الألوان الأصلية
        engine.restore();
        engine
    }

    fn backup(&self) -> PathBuf { self.folder.join("original_gamma.json") }

    fn store(&mut self) {
        let result = std::fs::create_dir_all(&self.folder).and_then(|_| {
            std::fs::write(self.folder.join("color_profiles.json"), serde_json::to_vec_pretty(&self.profiles)?)
        });
        if let Err(e) = result {
            self.status = e.to_string();
        }
    }

    pub fn save(&mut self, profile: Profile) {
        self.profiles.retain(|p| p.name != profile.name);
        self.profiles.push(profile);
        self.store();
    }

    pub fn delete(&mut self, name: &str) {
        if self.active.as_deref() == Some(name) {
            self.restore();
        }
        self.profiles.retain(|p| p.name != name);
        self.store();
    }

    fn set(&mut self, profile: &Profile) -> Result<(), String> {
        // لا نغير شيئا قبل حفظ الأصل على القرص
        if !self.backup().exists() {
            let original: Vec<Vec<u16>> = screen::read()?.iter().map(|c| c.to_vec()).collect();
            std::fs::create_dir_all(&self.folder).map_err(|e| e.to_string())?;
            let data = serde_json::to_vec(&original).map_err(|e| e.to_string())?;
            std::fs::write(self.backup(), data).map_err(|e| e.to_string())?;
        }
        screen::write(&ramp(profile))
    }

    pub fn apply(&mut self, name: &str, manual: bool) {
        let Some(profile) = self.profiles.iter().find(|p| p.name == name).cloned() else { return };
        match self.set(&profile) {
            Ok(()) => {
                self.active = Some(profile.name);
                self.manual = manual;
                self.status = "Applied".into();
            }
            Err(e) => {
                self.restore();
                self.status = format!("FAILED: {e}");
                self.paused = true;
            }
        }
    }

    pub fn restore(&mut self) {
        self.active = None;
        self.manual = false;
        let Ok(data) = std::fs::read(self.backup()) else { return };
        let original: Vec<Vec<u16>> = serde_json::from_slice(&data).unwrap_or_default();
        let mut ramp = [[0u16; 256]; 3];
        if original.len() != 3 || original.iter().any(|c| c.len() != 256) {
            self.status = "backup file is damaged".into();
            return;
        }
        for (target, source) in ramp.iter_mut().zip(&original) {
            target.copy_from_slice(source);
        }
        match screen::write(&ramp) {
            Ok(()) => {
                let _ = std::fs::remove_file(self.backup());
                self.status = "Original colors restored".into();
            }
            Err(e) => self.status = format!("RESTORE FAILED: {e}"),
        }
    }

    /// زر الاستعادة: لا نعيد التطبيق تلقائيا حتى تغلق اللعبة.
    pub fn stop(&mut self) {
        self.restore();
        self.paused = true;
    }

    pub fn tick(&mut self, running: &HashSet<String>) {
        if self.manual {
            return;
        }
        let wanted = self.profiles.iter()
            .find(|p| running.contains(&p.exe.to_lowercase())).map(|p| p.name.clone());
        match wanted {
            None => {
                self.paused = false;
                if self.active.is_some() { self.restore(); }
            }
            Some(name) if !self.paused && self.active.as_deref() != Some(name.as_str()) => self.apply(&name, false),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn neutral() -> Profile {
        Profile { name: "t".into(), exe: "t.exe".into(), brightness: 0.0, contrast: 1.0, gamma: 1.0, red: 1.0, green: 1.0, blue: 1.0 }
    }
    #[test]
    fn neutral_ramp_is_identity_and_extremes_are_clamped() {
        assert_eq!(ramp(&neutral())[0][128], 128 * 257);
        let wild = ramp(&Profile { brightness: -5.0, ..neutral() });
        assert!(wild[0][255] > 50_000);
    }
    /// يغير ألوان الشاشة لحظة ثم يعيدها.
    #[cfg(windows)]
    #[test]
    fn real_display_apply_and_restore() {
        let original = screen::read().unwrap();
        let written = screen::write(&ramp(&Profile { gamma: 1.1, ..neutral() }));
        let during = screen::read();
        screen::write(&original).unwrap();
        written.unwrap();
        assert!(during.unwrap() != original);
        assert!(screen::read().unwrap() == original);
    }
}
