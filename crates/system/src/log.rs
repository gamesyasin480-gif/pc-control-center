use std::io::Write;
use std::path::PathBuf;

pub fn path() -> PathBuf {
    let base = std::env::var_os("APPDATA").map_or_else(std::env::temp_dir, PathBuf::from);
    base.join("PCControlCenter").join("app.log")
}

pub fn write(level: &str, message: &str) {
    let file = path();
    let _ = file.parent().map(std::fs::create_dir_all);
    let time = std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_secs());
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(file) {
        let _ = writeln!(f, "{time} [{level}] {message}");
    }
}
