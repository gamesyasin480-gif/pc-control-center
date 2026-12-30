#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod updater;

use pcc_monitor::{Monitor, Reading};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;
use tauri::State;
use task_manager::core::{self, Command, Id, Snapshot};
use task_manager::{files, log};
use pcc_color::{Engine, Profile};

type Colors = Arc<Mutex<Engine>>;

fn engine(state: &Colors) -> std::sync::MutexGuard<'_, Engine> {
    state.lock().unwrap_or_else(|e| e.into_inner())
}

#[tauri::command]
fn colors(state: State<Colors>) -> Value {
    let e = engine(&state);
    json!({ "profiles": e.profiles, "active": e.active, "status": e.status })
}

#[tauri::command]
fn color_save(state: State<Colors>, profile: Profile) {
    engine(&state).save(profile)
}

#[tauri::command]
fn color_delete(state: State<Colors>, name: String) {
    engine(&state).delete(&name)
}

#[tauri::command]
fn color_apply(state: State<Colors>, name: String) {
    engine(&state).apply(&name, true)
}

#[tauri::command]
fn color_restore(state: State<Colors>) {
    engine(&state).stop()
}

type Shared = Arc<Mutex<Vec<Reading>>>;

struct App {
    commands: Mutex<mpsc::Sender<Command>>,
    shared: Arc<Mutex<Snapshot>>,
    // ما عُرض على المستخدم هو وحده ما يُحذف
    temp: Mutex<Vec<(u64, PathBuf)>>,
}

impl App {
    fn send(&self, command: Command) -> Result<(), String> {
        self.commands.lock().map_err(|e| e.to_string())?.send(command).map_err(|e| e.to_string())
    }
}

#[tauri::command]
fn snapshot(app: State<App>) -> Value {
    let s = app.shared.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let groups: Vec<Value> = s.groups.iter().map(|g| json!({
        "name": g.name, "cpu": g.cpu, "mem": g.mem >> 20, "ids": g.ids,
        "limit": g.limit, "safe": g.safe, "path": g.path, "pid": g.ids.first().map(|i| i.0)
    })).collect();
    json!({ "groups": groups, "cpu": s.cpu, "ram": s.ram, "message": s.message })
}

#[tauri::command]
fn kill(app: State<App>, name: String, ids: Vec<Id>) -> Result<(), String> {
    app.send(Command::Kill(name, ids))
}

#[tauri::command]
fn limit(app: State<App>, name: String, cores: usize, mb: usize) -> Result<(), String> {
    app.send(Command::Limit(name, cores, mb))
}

#[tauri::command]
fn unlimit(app: State<App>, name: String) -> Result<(), String> {
    app.send(Command::Unlimit(name))
}

#[tauri::command(async)]
fn find_temp(app: State<App>) -> Value {
    let found = if cfg!(windows) {
        files::old_files(&std::env::temp_dir(), Duration::from_secs(86_400))
    } else { Vec::new() };
    let result = json!({ "count": found.len(), "mb": found.iter().map(|f| f.0).sum::<u64>() >> 20,
        "folder": std::env::temp_dir().display().to_string() });
    *app.temp.lock().unwrap_or_else(|e| e.into_inner()) = found;
    result
}

#[tauri::command(async)]
fn delete_temp(app: State<App>) -> Value {
    let list = std::mem::take(&mut *app.temp.lock().unwrap_or_else(|e| e.into_inner()));
    let (deleted, skipped) = files::delete(&list);
    log::write("INFO", &format!("cleanup: deleted {deleted}, skipped {skipped}"));
    json!({ "deleted": deleted, "skipped": skipped })
}

#[tauri::command(async)]
fn big_files() -> Vec<Value> {
    std::env::var_os("USERPROFILE").map_or_else(Vec::new, |home| files::biggest(home.as_ref(), 50))
        .into_iter().map(|(size, p)| json!({ "mb": size >> 20, "path": p.display().to_string() })).collect()
}

#[tauri::command]
fn startup_apps() -> Result<(), String> {
    if !cfg!(windows) {
        return Err("Windows only".into());
    }
    std::process::Command::new("explorer").arg("ms-settings:startupapps").spawn()
        .map(|_| ()).map_err(|e| e.to_string())
}

#[tauri::command]
fn readings(state: tauri::State<Shared>) -> Vec<Reading> {
    state.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn main() {
    let shared = Shared::default();
    let out = shared.clone();
    // المراقبة في خيط مستقل، وعند تعطلها يعاد إنشاؤها
    std::thread::spawn(move || loop {
        let target = out.clone();
        let _ = std::thread::spawn(move || {
            let mut monitor = Monitor::new();
            loop {
                std::thread::sleep(Duration::from_secs(1));
                let sample = monitor.sample();
                *target.lock().unwrap_or_else(|e| e.into_inner()) = sample;
            }
        }).join();
        out.lock().unwrap_or_else(|e| e.into_inner()).clear();
        std::thread::sleep(Duration::from_secs(5));
    });
    std::panic::set_hook(Box::new(|info| log::write("PANIC", &info.to_string())));
    let (commands, snap) = core::start();
    let color: Colors = Arc::new(Mutex::new(Engine::load()));
    let watcher = color.clone();
    std::thread::spawn(move || {
        let mut system = sysinfo::System::new();
        loop {
            system.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
            let running = system.processes().values()
                .map(|p| p.name().to_string_lossy().to_lowercase()).collect();
            engine(&watcher).tick(&running);
            std::thread::sleep(Duration::from_secs(2));
        }
    });
    tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(updater::Updates::default())
        .manage(shared)
        .manage(color)
        .manage(App { commands: Mutex::new(commands), shared: snap, temp: Mutex::default() })
        .invoke_handler(tauri::generate_handler![readings,
            snapshot, kill, limit, unlimit, find_temp, delete_temp, big_files, startup_apps,
            colors, color_save, color_delete, color_apply, color_restore,
            updater::version, updater::update_check, updater::update_download,
            updater::update_progress, updater::update_install])
        .build(tauri::generate_context!())
        .expect("failed to start")
        .run(|app, event| {
            // إعادة إعدادات التطبيقات عند الإغلاق العادي
            if let tauri::RunEvent::Exit = event {
                engine(&tauri::Manager::state::<Colors>(app)).restore();
                let (done, wait) = mpsc::channel();
                if tauri::Manager::state::<App>(app).send(Command::Shutdown(done)).is_ok() {
                    let _ = wait.recv_timeout(Duration::from_secs(3));
                }
            }
        });
}
