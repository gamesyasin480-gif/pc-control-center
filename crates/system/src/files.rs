use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// يمر على الملفات دون اتباع الوصلات.
fn walk(dir: &Path, visit: &mut impl FnMut(PathBuf, std::fs::Metadata)) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let Ok(meta) = std::fs::symlink_metadata(entry.path()) else { continue };
        if meta.is_dir() {
            walk(&entry.path(), visit);
        } else if meta.is_file() {
            visit(entry.path(), meta);
        }
    }
}

/// يجمع المرشحين للحذف فقط، ولا يحذف شيئا.
pub fn old_files(dir: &Path, age: Duration) -> Vec<(u64, PathBuf)> {
    let mut found = Vec::new();
    walk(dir, &mut |path, meta| {
        let old = meta.modified().ok()
            .and_then(|t| SystemTime::now().duration_since(t).ok())
            .is_some_and(|a| a > age);
        if old {
            found.push((meta.len(), path));
        }
    });
    found
}

/// يعيد (المحذوف، الفاشل).
pub fn delete(files: &[(u64, PathBuf)]) -> (usize, usize) {
    let done = files.iter().filter(|(_, p)| std::fs::remove_file(p).is_ok()).count();
    (done, files.len() - done)
}

pub fn biggest(dir: &Path, count: usize) -> Vec<(u64, PathBuf)> {
    let mut found = Vec::new();
    walk(dir, &mut |path, meta| {
        if meta.len() > 50 << 20 {
            found.push((meta.len(), path));
        }
    });
    found.sort_by(|a, b| b.0.cmp(&a.0));
    found.truncate(count);
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_never_deletes_and_respects_age() {
        let dir = std::env::temp_dir().join(format!("pcc_test_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (old, new) = (dir.join("old"), dir.join("new"));
        std::fs::write(&new, "x").unwrap();
        let file = std::fs::File::create(&old).unwrap();
        file.set_modified(SystemTime::now() - Duration::from_secs(200_000)).unwrap();
        drop(file);
        let found = old_files(&dir, Duration::from_secs(86_400));
        assert!(old.exists() && found.len() == 1);
        assert_eq!(delete(&found), (1, 0));
        assert!(!old.exists() && new.exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
