//! التحديث: التوقيع تتحقق منه إضافة Tauri، وبصمة SHA-256 نتحقق منها هنا.
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Mutex;
use tauri::{AppHandle, State};
use tauri_plugin_updater::{Update, UpdaterExt};
use task_manager::log;

#[derive(Default)]
pub struct Updates {
    found: Mutex<Option<Update>>,
    ready: Mutex<Option<(Update, Vec<u8>)>>,
    done: AtomicU64,
    total: AtomicU64,
}

fn sha_matches(bytes: &[u8], expected: &str) -> bool {
    let hex: String = Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect();
    hex.eq_ignore_ascii_case(expected.trim())
}

fn fail(e: impl ToString) -> String {
    let text = e.to_string();
    log::write("UPDATE", &text);
    text
}

#[tauri::command]
pub fn version(app: AppHandle) -> String {
    app.package_info().version.to_string()
}

#[tauri::command]
pub async fn update_check(app: AppHandle, state: State<'_, Updates>) -> Result<Value, String> {
    let key = app.config().plugins.0.get("updater").and_then(|c| c.get("pubkey")).and_then(Value::as_str);
    if key.map_or(true, str::is_empty) {
        return Err("not-configured".into());
    }
    let update = app.updater().map_err(fail)?.check().await.map_err(fail)?;
    let info = update.as_ref().map(|u| json!({ "version": u.version, "notes": u.body }));
    *state.found.lock().map_err(fail)? = update;
    Ok(info.unwrap_or(Value::Null))
}

#[tauri::command]
pub async fn update_download(state: State<'_, Updates>) -> Result<(), String> {
    let update = state.found.lock().map_err(fail)?.clone().ok_or("check for updates first")?;
    state.done.store(0, Relaxed);
    state.total.store(0, Relaxed);
    let bytes = update.download(|chunk, total| {
        state.done.fetch_add(chunk as u64, Relaxed);
        state.total.store(total.unwrap_or(0), Relaxed);
    }, || {}).await.map_err(fail)?;
    let expected = update.raw_json.get("sha256").and_then(Value::as_str)
        .ok_or_else(|| fail("release has no SHA-256, rejected"))?;
    if !sha_matches(&bytes, expected) {
        return Err(fail("SHA-256 mismatch, rejected"));
    }
    *state.ready.lock().map_err(fail)? = Some((update, bytes));
    Ok(())
}

#[tauri::command]
pub fn update_progress(state: State<Updates>) -> (u64, u64) {
    (state.done.load(Relaxed), state.total.load(Relaxed))
}

/// يستدعى بعد موافقة المستخدم فقط. على ويندوز يغلق البرنامج ويشغل المثبت.
#[tauri::command]
pub fn update_install(state: State<Updates>) -> Result<(), String> {
    let ready = state.ready.lock().map_err(fail)?;
    let (update, bytes) = ready.as_ref().ok_or("nothing downloaded")?;
    log::write("UPDATE", &format!("installing {}", update.version));
    update.install(bytes).map_err(fail)
}

#[cfg(test)]
mod tests {
    #[test]
    fn rejects_wrong_hash() {
        let good = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert!(super::sha_matches(b"abc", good));
        assert!(!super::sha_matches(b"abd", good));
    }
}
