//! منطق النظام في خيط خلفي. الواجهة ترسل أوامر وتقرأ اللقطة (يناسب Tauri لاحقا).
use crate::{limits, log};
use std::collections::{BTreeMap, HashMap};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};
use sysinfo::{Pid, ProcessesToUpdate, System};

const PROTECTED: &[&str] = &[
    "system", "registry", "smss.exe", "csrss.exe", "wininit.exe", "winlogon.exe",
    "services.exe", "lsass.exe", "svchost.exe", "dwm.exe", "explorer.exe",
    "fontdrvhost.exe", "msmpeng.exe", "secure system",
];

pub fn protected(name: &str) -> bool {
    PROTECTED.contains(&name.to_lowercase().as_str())
}

/// (PID، وقت البدء) حتى لا نصيب عملية أعادت استخدام الرقم.
pub type Id = (u32, u64);

#[derive(Clone, Default)]
pub struct Group {
    pub name: String,
    pub cpu: f32,
    pub mem: u64,
    pub ids: Vec<Id>,
    pub limit: Option<String>,
    pub path: Option<String>,
    pub safe: bool,
}

/// محمي إذا كان داخل مجلد ويندوز، أو تعذرت قراءة مساره.
pub fn system_path(path: Option<&str>, windows_dir: &str) -> bool {
    path.map_or(true, |p| p.to_lowercase().starts_with(&format!("{}\\", windows_dir.to_lowercase())))
}

pub fn group(rows: impl Iterator<Item = (String, f32, u64, Id)>) -> Vec<Group> {
    let mut map: BTreeMap<String, Group> = BTreeMap::new();
    for (name, cpu, mem, id) in rows {
        let g = map.entry(name.clone()).or_default();
        g.name = name;
        g.cpu += cpu;
        g.mem += mem;
        g.ids.push(id);
    }
    let mut list: Vec<_> = map.into_values().collect();
    list.sort_by(|a, b| b.mem.cmp(&a.mem));
    list
}

#[derive(Clone, Default)]
pub struct Snapshot {
    pub groups: Vec<Group>,
    pub cpu: Vec<f32>,
    pub ram: Vec<f32>,
    pub message: String,
}

pub enum Command {
    Kill(String, Vec<Id>),
    Limit(String, usize, usize),
    Unlimit(String),
    /// يستعيد كل الحدود ثم ينهي الخيط.
    Shutdown(mpsc::Sender<()>),
}

struct Rule {
    cores: usize,
    mb: usize,
    saved: HashMap<Id, limits::Original>,
}

fn enforce(rule: &mut Rule, ids: &[Id]) -> String {
    let share = if rule.mb == 0 { 0 } else { (rule.mb / ids.len().max(1)).max(10) };
    let (mut ok, mut error) = (0, String::new());
    for &id in ids {
        let result = limits::read(id.0).and_then(|before| {
            rule.saved.entry(id).or_insert(before);
            limits::apply(id.0, rule.cores, share)
        });
        match result {
            Ok(()) => ok += 1,
            Err(e) => error = e,
        }
    }
    if ok == ids.len() {
        format!("Applied {ok}/{ok}")
    } else {
        format!("{} {ok}/{}: {error}", if ok == 0 { "FAILED" } else { "Partial" }, ids.len())
    }
}

pub fn start() -> (mpsc::Sender<Command>, Arc<Mutex<Snapshot>>) {
    let (tx, rx) = mpsc::channel();
    let shared = Arc::new(Mutex::new(Snapshot { cpu: vec![0.0; 60], ram: vec![0.0; 60], ..Default::default() }));
    let out = shared.clone();
    std::thread::spawn(move || {
        let mut sys = System::new_all();
        let mut rules: BTreeMap<String, Rule> = BTreeMap::new();
        let mut states: BTreeMap<String, String> = BTreeMap::new();
        let mut next = Instant::now();
        let mut message = String::new();
        let mut blocked = std::collections::HashSet::<String>::new();
        let windows_dir = std::env::var("SystemRoot").ok();
        loop {
            match rx.recv_timeout(next.saturating_duration_since(Instant::now())) {
                Ok(Command::Kill(name, ids)) if !protected(&name) && !blocked.contains(&name) => {
                    sys.refresh_processes(ProcessesToUpdate::All, true);
                    let done = ids.iter().filter(|(pid, start)| {
                        sys.process(Pid::from_u32(*pid)).is_some_and(|p| p.start_time() == *start && p.kill())
                    }).count();
                    message = format!("Ended {done}/{} of {name}", ids.len());
                    log::write("INFO", &message);
                }
                Ok(Command::Kill(name, _)) => message = format!("{name} is protected"),
                Ok(Command::Limit(name, cores, mb)) if !protected(&name) && !blocked.contains(&name) => {
                    rules.insert(name, Rule { cores, mb, saved: HashMap::new() });
                    next = Instant::now();
                }
                Ok(Command::Limit(..)) => {}
                Ok(Command::Unlimit(name)) => {
                    if let Some(rule) = rules.remove(&name) {
                        let failed = rule.saved.iter().filter(|(id, o)| {
                            // نتجاوز العمليات التي انتهت
                            sys.process(Pid::from_u32(id.0)).is_some_and(|p| p.start_time() == id.1)
                                && limits::restore(id.0, **o).map_err(|e| log::write("ERROR", &e)).is_err()
                        }).count();
                        message = format!("Limit removed from {name}, {failed} failed");
                        states.remove(&name);
                    }
                    next = Instant::now();
                }
                Ok(Command::Shutdown(done)) => {
                    for rule in rules.values() {
                        for (id, original) in &rule.saved {
                            if sys.process(Pid::from_u32(id.0)).is_some_and(|p| p.start_time() == id.1) {
                                if let Err(e) = limits::restore(id.0, *original) {
                                    log::write("ERROR", &e);
                                }
                            }
                        }
                    }
                    let _ = done.send(());
                    return;
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
            if Instant::now() < next {
                continue;
            }
            next = Instant::now() + Duration::from_secs(2);
            sys.refresh_cpu_usage();
            sys.refresh_memory();
            sys.refresh_processes(ProcessesToUpdate::All, true);
            let cores = sys.cpus().len().max(1) as f32;
            let mut groups = group(sys.processes().iter()
                .filter(|(_, p)| p.thread_kind().is_none())
                .map(|(pid, p)| (p.name().to_string_lossy().into_owned(),
                    p.cpu_usage() / cores, p.memory(), (pid.as_u32(), p.start_time()))));
            blocked.clear();
            for g in &mut groups {
                let paths: Vec<Option<String>> = g.ids.iter().map(|id| sys.process(Pid::from_u32(id.0))
                    .and_then(|p| p.exe()).map(|p| p.display().to_string())).collect();
                let system = windows_dir.as_deref()
                    .is_some_and(|dir| paths.iter().any(|p| system_path(p.as_deref(), dir)));
                g.safe = !protected(&g.name) && !system;
                if !g.safe {
                    blocked.insert(g.name.clone());
                }
                g.path = paths.into_iter().flatten().next();
                if let Some(rule) = rules.get_mut(&g.name) {
                    let state = enforce(rule, &g.ids);
                    if states.get(&g.name) != Some(&state) {
                        log::write("LIMIT", &format!("{}: {state}", g.name));
                        states.insert(g.name.clone(), state.clone());
                    }
                    g.limit = Some(state);
                }
            }
            let mut s = out.lock().unwrap_or_else(|e| e.into_inner());
            s.groups = groups;
            s.message = message.clone();
            let ram = sys.used_memory() as f32 / sys.total_memory().max(1) as f32 * 100.0;
            s.cpu.remove(0);
            s.cpu.push(sys.global_cpu_usage());
            s.ram.remove(0);
            s.ram.push(ram);
        }
    });
    (tx, shared)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_by_name_and_sorts_by_memory() {
        let rows = [("a", 1, 1), ("b", 5, 2), ("a", 2, 3)];
        let g = group(rows.iter().map(|r| (r.0.to_string(), 0.0, r.1, (r.2, 0))));
        assert_eq!((g[0].name.as_str(), g[1].mem, g[1].ids.len()), ("b", 3, 2));
    }

    #[test]
    fn windows_folder_and_unknown_paths_are_protected() {
        let dir = r"C:\Windows";
        assert!(system_path(Some(r"c:\windows\System32\a.exe"), dir) && system_path(None, dir));
        assert!(!system_path(Some(r"C:\Windows.old\a.exe"), dir));
    }

    #[test]
    fn system_processes_are_protected() {
        assert!(protected("LSASS.exe") && !protected("chrome.exe"));
    }
}
