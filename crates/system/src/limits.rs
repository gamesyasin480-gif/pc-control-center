//! حدود الموارد: لا تعتبر ناجحة إلا بعد قراءتها من النظام.

/// الإعدادات السابقة للعملية، لاستعادتها عند إزالة الحد.
#[derive(Clone, Copy)]
pub struct Original {
    mask: usize,
    min: usize,
    max: usize,
    flags: u32,
}

#[cfg(windows)]
mod os {
    use super::Original;
    use std::io::Error;

    #[link(name = "kernel32")]
    extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> isize;
        fn CloseHandle(h: isize) -> i32;
        fn GetProcessAffinityMask(h: isize, process: *mut usize, system: *mut usize) -> i32;
        fn SetProcessAffinityMask(h: isize, mask: usize) -> i32;
        fn GetProcessWorkingSetSizeEx(h: isize, min: *mut usize, max: *mut usize, flags: *mut u32) -> i32;
        fn SetProcessWorkingSetSizeEx(h: isize, min: usize, max: usize, flags: u32) -> i32;
    }

    struct Handle(isize);
    impl Drop for Handle {
        fn drop(&mut self) {
            unsafe { CloseHandle(self.0) };
        }
    }

    fn check(ok: i32, what: &str) -> Result<(), String> {
        if ok == 0 { Err(format!("{what}: {}", Error::last_os_error())) } else { Ok(()) }
    }

    fn open(pid: u32) -> Result<Handle, String> {
        let h = unsafe { OpenProcess(0x0100 | 0x0200 | 0x0400, 0, pid) };
        check((h != 0) as i32, "open process")?;
        Ok(Handle(h))
    }

    pub fn read(pid: u32) -> Result<Original, String> {
        let h = open(pid)?;
        let (mut mask, mut system, mut min, mut max, mut flags) = (0, 0, 0, 0, 0);
        unsafe {
            check(GetProcessAffinityMask(h.0, &mut mask, &mut system), "read affinity")?;
            check(GetProcessWorkingSetSizeEx(h.0, &mut min, &mut max, &mut flags), "read memory")?;
        }
        Ok(Original { mask, min, max, flags })
    }

    pub fn apply(pid: u32, cores: usize, mb: usize) -> Result<(), String> {
        let h = open(pid)?;
        if cores > 0 {
            let (mut mask, mut system) = (0usize, 0usize);
            unsafe { check(GetProcessAffinityMask(h.0, &mut mask, &mut system), "read affinity")? };
            // أول N نواة من المتاحة
            let wanted = (0..usize::BITS).map(|i| 1usize << i)
                .filter(|bit| system & bit != 0).take(cores).fold(0, |a, b| a | b);
            unsafe {
                check(SetProcessAffinityMask(h.0, wanted), "set affinity")?;
                check(GetProcessAffinityMask(h.0, &mut mask, &mut system), "verify affinity")?;
            }
            if mask != wanted {
                return Err("affinity was not applied".into());
            }
        }
        if mb > 0 {
            let (mut min, mut max, mut flags) = (0, 0, 0);
            unsafe {
                check(SetProcessWorkingSetSizeEx(h.0, 1 << 20, mb << 20, 2 | 4), "set memory")?;
                check(GetProcessWorkingSetSizeEx(h.0, &mut min, &mut max, &mut flags), "verify memory")?;
            }
            if flags & 4 == 0 || max > (mb << 20) + (1 << 16) {
                return Err("memory cap was not applied".into());
            }
        }
        Ok(())
    }

    pub fn restore(pid: u32, o: Original) -> Result<(), String> {
        let h = open(pid)?;
        let flags = (if o.flags & 1 != 0 { 1 } else { 2 }) | (if o.flags & 4 != 0 { 4 } else { 8 });
        unsafe {
            check(SetProcessAffinityMask(h.0, o.mask), "restore affinity")?;
            check(SetProcessWorkingSetSizeEx(h.0, o.min, o.max, flags), "restore memory")
        }
    }
}

#[cfg(not(windows))]
mod os {
    use super::Original;
    const NO: &str = "limits are supported on Windows only";
    pub fn read(_: u32) -> Result<Original, String> { Err(NO.into()) }
    pub fn apply(_: u32, _: usize, _: usize) -> Result<(), String> { Err(NO.into()) }
    pub fn restore(_: u32, _: Original) -> Result<(), String> { Err(NO.into()) }
}

pub use os::{apply, read, restore};

#[cfg(all(test, windows))]
mod tests {
    #[test]
    fn apply_verify_and_restore_on_real_process() {
        let mut child = std::process::Command::new("ping")
            .args(["-n", "30", "127.0.0.1"])
            .stdout(std::process::Stdio::null()).spawn().unwrap();
        let before = super::read(child.id()).unwrap();
        let applied = super::apply(child.id(), 1, 100);
        let during = super::read(child.id()).unwrap();
        let restored = super::restore(child.id(), before);
        let after = super::read(child.id()).unwrap();
        let _ = child.kill();
        applied.unwrap();
        restored.unwrap();
        assert_eq!(during.mask.count_ones(), 1);
        assert_eq!(after.mask, before.mask);
    }
}
