use nvml_wrapper::enum_wrappers::device::{Clock, TemperatureSensor};
use nvml_wrapper::Nvml;
use serde::Serialize;
use std::time::Instant;
use sysinfo::{Disks, Networks, System};

/// value = None تعني غير مدعوم. لا توجد قيم مخترعة.
#[derive(Serialize, Clone)]
pub struct Reading {
    pub group: &'static str,
    pub name: String,
    pub value: Option<f64>,
    pub unit: &'static str,
    pub source: &'static str,
}

fn reading(group: &'static str, name: impl Into<String>, value: Option<f64>, unit: &'static str, source: &'static str) -> Reading {
    Reading { group, name: name.into(), value, unit, source }
}

pub struct Monitor {
    system: System,
    networks: Networks,
    nvml: Option<Nvml>,
    last: Instant,
}

impl Monitor {
    pub fn new() -> Self {
        Self { system: System::new_all(), networks: Networks::new_with_refreshed_list(), nvml: Nvml::init().ok(), last: Instant::now() }
    }

    pub fn sample(&mut self) -> Vec<Reading> {
        self.system.refresh_cpu_all();
        self.system.refresh_memory();
        self.networks.refresh();
        let seconds = self.last.elapsed().as_secs_f64().max(0.1);
        self.last = Instant::now();
        let gb = |bytes: u64| Some(bytes as f64 / 1_073_741_824.0);
        let cpus = self.system.cpus();
        let mut out = vec![
            reading("cpu", "usage", Some(self.system.global_cpu_usage() as f64), "%", "sysinfo"),
            reading("cpu", "frequency", cpus.first().map(|c| c.frequency() as f64).filter(|f| *f > 0.0), "MHz", "sysinfo"),
            reading("cpu", "temperature", None, "°C", "needs driver"),
            reading("ram", "used", gb(self.system.used_memory()), "GB", "sysinfo"),
            reading("ram", "total", gb(self.system.total_memory()), "GB", "sysinfo"),
        ];
        for (i, c) in cpus.iter().enumerate() {
            out.push(reading("core", format!("{}", i + 1), Some(c.cpu_usage() as f64), "%", "sysinfo"));
        }
        for disk in Disks::new_with_refreshed_list().iter() {
            let used = disk.total_space().saturating_sub(disk.available_space());
            let percent = (disk.total_space() > 0).then(|| used as f64 * 100.0 / disk.total_space() as f64);
            out.push(reading("disk", disk.mount_point().display().to_string(), percent, "%", "sysinfo"));
        }
        let (down, up) = self.networks.iter().fold((0, 0), |a, (_, n)| (a.0 + n.received(), a.1 + n.transmitted()));
        for (name, bytes) in [("download", down), ("upload", up)] {
            out.push(reading("network", name, Some(bytes as f64 / 1_048_576.0 / seconds), "MB/s", "sysinfo"));
        }
        let gpu = self.nvml.as_ref().and_then(|n| n.device_by_index(0).ok());
        let g = gpu.as_ref();
        for (name, value, unit) in [
            ("usage", g.and_then(|d| d.utilization_rates().ok()).map(|u| u.gpu as f64), "%"),
            ("temperature", g.and_then(|d| d.temperature(TemperatureSensor::Gpu).ok()).map(f64::from), "°C"),
            ("frequency", g.and_then(|d| d.clock_info(Clock::Graphics).ok()).map(f64::from), "MHz"),
            ("vram", g.and_then(|d| d.memory_info().ok()).and_then(|m| gb(m.used)), "GB"),
            ("power", g.and_then(|d| d.power_usage().ok()).map(|mw| mw as f64 / 1000.0), "W"),
            ("fan", g.and_then(|d| d.fan_speed(0).ok()).map(f64::from), "%"),
        ] {
            out.push(reading("gpu", name, value, unit, "NVIDIA NVML"));
        }
        out
    }
}

impl Default for Monitor {
    fn default() -> Self { Self::new() }
}

#[cfg(test)]
mod tests {
    #[test]
    fn reports_real_memory_and_never_fakes_cpu_temperature() {
        let all = super::Monitor::new().sample();
        let find = |g: &str, n: &str| all.iter().find(|r| r.group == g && r.name == n).unwrap().value;
        assert!(find("ram", "total").unwrap() > 0.0);
        assert!(find("cpu", "temperature").is_none());
    }
}
