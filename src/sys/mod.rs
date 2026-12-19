//! Linux system backend: `/proc` sampling, desktop metadata, systemd services
//! and process control. Everything here is UI-agnostic.

pub mod actions;
pub mod desktop;
pub mod procfs;
pub mod services;
mod nethogs;

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// How many samples every graph keeps (2 minutes at the default 1 s cadence).
pub const HISTORY_LEN: usize = 120;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ProcGroup {
    #[default]
    Apps,
    Background,
    System,
}

#[derive(Clone, Debug, Default)]
pub struct ProcessInfo {
    pub pid: u32,
    pub ppid: u32,
    pub name: String,
    pub display_name: String,
    pub exe: String,
    pub cmdline: String,
    pub description: String,
    pub user: String,
    pub uid: u32,
    pub state: char,
    pub status: String,
    /// Share of total machine CPU capacity (all logical processors sum to 100%).
    pub cpu_pct: f32,
    /// Total CPU time consumed since process start, in seconds.
    pub cpu_time_secs: f64,
    /// Resident set size in bytes.
    pub memory: u64,
    /// Private (anonymous) memory in bytes.
    pub private_memory: u64,
    pub disk_read_rate: f64,
    pub disk_write_rate: f64,
    pub disk_total: u64,
    pub threads: u32,
    pub handles: u32,
    //network
    pub net_send_rate: f64,
    pub net_recv_rate: f64,
    pub net_available: bool,
    pub nice: i32,
    pub priority: i32,
    pub policy: String,
    pub start_time: u64,
    pub group: ProcGroup,
    pub app_key: Option<String>,
    pub app_name: String,
    pub icon_hint: String,
    pub unit: String,
    pub cgroup: String,
    pub gpu_mem: u64,
    pub gpu_pct: f32,
    /// Busiest GPU engine in the last sample (e.g. "3D", "Copy",
    /// "Video Decode", "Compute"); empty when the process is not using one.
    pub gpu_engine: String,
    pub affinity: u64,
    pub ncpu: usize,
    pub suspended: bool,
    pub efficiency: bool,
    pub kernel_thread: bool,
    pub command_label: String,
}

impl ProcessInfo {
    pub fn status_label(&self) -> &'static str {
        if self.suspended {
            "Suspended"
        } else if self.efficiency {
            "Efficiency mode"
        } else {
            ""
        }
    }
}

/// Aggregated resource usage for one app (a group of processes).
#[derive(Clone, Debug, Default)]
pub struct GroupStats {
    pub key: String,
    pub name: String,
    pub icon_hint: String,
    pub pids: Vec<u32>,
    pub cpu_pct: f32,
    pub memory: u64,
    pub disk_rate: f64,
    //network
    pub net_send_rate: f64,
    pub net_recv_rate: f64,
    pub gpu_pct: f32,
    pub gpu_mem: u64,
    /// Busiest GPU engine among the group's processes.
    pub gpu_engine: String,
    /// GPU percentage of the process that contributed `gpu_engine`.
    pub gpu_engine_pct: f32,
    pub threads: u32,
    pub gpu_mem_total: u64,
    pub suspended: bool,
    pub efficiency: bool,
    pub command: String,
}

#[derive(Clone, Debug, Default)]
pub struct CacheInfo {
    pub level: u8,        // 1, 2, 3, ...
    pub kind: String,     // "Data", "Instruction", "Unified"
    pub size: u64,        // bytes
}

#[derive(Clone, Debug, Default)]
pub struct CpuStats {
    pub usage: f32,
    pub per_core: Vec<f32>,
    pub speed_mhz: f32,
    pub base_mhz: f32,
    pub max_mhz: f32,
    pub processes: u32,
    pub threads: u32,
    pub handles: u32,
    pub logical: usize,
    pub physical: usize,
    pub sockets: usize,
    pub uptime_secs: u64,
    pub virtualization: bool,
    pub model: String,
    pub caches: Vec<CacheInfo>,
    pub temperature_c: Option<f32>,
}

#[derive(Clone, Debug, Default)]
pub struct MemStats {
    pub total: u64,
    pub used: u64,
    pub available: u64,
    pub cached: u64,
    pub free: u64,
    pub committed: u64,
    pub commit_limit: u64,
    pub paged_pool: u64,
    pub nonpaged_pool: u64,
    pub swap_total: u64,
    pub swap_used: u64,
    pub speed_mhz: f32,
    pub slots_used: u32,
    pub slots_total: u32,
    pub used_pct: f32,
}

#[derive(Clone, Debug, Default)]
pub struct DiskStats {
    pub name: String,
    pub model: String,
    pub kind: String,
    pub read_rate: f64,
    pub write_rate: f64,
    pub read_iops: f32,
    pub write_iops: f32,
    pub active_pct: f32,
    pub capacity: u64,
    pub temperature_c: Option<f32>,
    pub is_system: bool,
}

#[derive(Clone, Debug, Default)]
pub struct NetStats {
    pub name: String,
    pub display: String,
    pub kind: String,
    pub send_rate: f64,
    pub recv_rate: f64,
    pub total_sent: u64,
    pub total_recv: u64,
    pub link_speed_bps: u64,
    pub ip: String,
    pub mac: String,
    pub usage_pct: f32,
    pub is_primary: bool,
}

#[derive(Clone, Debug, Default)]
pub struct GpuStats {
    pub key: String,
    pub name: String,
    pub vendor: String,
    pub driver: String,
    pub pci: String,
    pub usage_pct: f32,
    pub mem_used: u64,
    pub mem_total: u64,
    pub temperature_c: Option<f32>,
    pub power_draw_w: Option<f32>,
    pub power_limit_w: Option<f32>,
    pub clock_core_mhz: Option<u32>,
    pub clock_mem_mhz: Option<u32>,
    pub engines: Vec<(String, f32)>,
    pub processes: u32,
}

#[derive(Clone, Debug, Default)]
pub struct ServiceInfo {
    pub name: String,
    pub description: String,
    pub pid: u32,
    pub state: String,
    pub sub_state: String,
    pub status: String,
    pub startup_type: String,
    pub group: String,
    pub logon_as: String,
}

#[derive(Clone, Debug, Default)]
pub struct StartupApp {
    pub id: String,
    pub name: String,
    pub publisher: String,
    pub command: String,
    pub path: String,
    pub source: String,
    pub enabled: bool,
    pub impact: String,
    pub startup_type: String,
    pub icon_hint: String,
    pub system_entry: bool,
}

#[derive(Clone, Debug, Default)]
pub struct UserStats {
    pub uid: u32,
    pub name: String,
    pub full_name: String,
    pub is_admin: bool,
    pub is_current: bool,
    pub processes: u32,
    pub cpu_pct: f32,
    pub memory: u64,
    pub disk_rate: f64,
    pub pids: Vec<u32>,
    pub top_cpu: f32,
    pub status: String,
}

#[derive(Clone, Debug, Default)]
pub struct AppHistoryEntry {
    pub key: String,
    pub name: String,
    pub icon_hint: String,
    pub cpu_time_secs: f64,
    pub current_cpu: f32,
    pub memory: u64,
    pub processes: u32,
    pub first_seen: u64,
}

#[derive(Clone, Debug, Default)]
pub struct HostInfo {
    pub hostname: String,
    pub os_name: String,
    pub kernel: String,
    pub cpu_model: String,
    pub logical: usize,
    pub physical: usize,
    pub mem_total: u64,
    pub arch: String,
    pub uptime_origin: u64,
}

#[derive(Clone, Debug, Default)]
pub struct History {
    pub cpu: Vec<f32>,
    pub mem: Vec<f32>,
    pub disk: Vec<f32>,
    pub disk_read: Vec<f32>,
    pub disk_write: Vec<f32>,
    pub net: Vec<f32>,
    pub net_send: Vec<f32>,
    pub net_recv: Vec<f32>,
    pub gpu: Vec<f32>,
    pub gpu_mem: Vec<f32>,
    pub cpu_cores: Vec<Vec<f32>>,
}

pub fn push_series(series: &mut Vec<f32>, value: f32) {
    if series.len() >= HISTORY_LEN {
        series.remove(0);
    }
    series.push(if value.is_finite() {
        value.max(0.0)
    } else {
        0.0
    });
}

#[derive(Clone, Debug, Default)]
pub struct Overview {
    pub processes: usize,
    pub threads: u32,
    pub handles: u32,
    pub cpu_usage: f32,
    pub mem_pct: f32,
    pub disk_pct: f32,
    pub net_rate: f64,
    pub gpu_pct: f32,
}

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub generation: u64,
    pub time_secs: u64,
    pub processes: Vec<ProcessInfo>,
    pub by_pid: HashMap<u32, usize>,
    pub groups: HashMap<String, GroupStats>,
    pub cpu: CpuStats,
    pub mem: MemStats,
    pub net_per_process: bool,
    pub disks: Vec<DiskStats>,
    pub nets: Vec<NetStats>,
    pub gpus: Vec<GpuStats>,
    pub services: Vec<ServiceInfo>,
    pub startup: Vec<StartupApp>,
    pub users: Vec<UserStats>,
    pub host: HostInfo,
    pub overview: Overview,
    pub history: History,
    pub app_history: Vec<AppHistoryEntry>,
    pub sample_ms: f32,
    pub speed_ms: u64,
    pub load_avg: (f32, f32, f32),
    pub sample_error: Option<String>,
}

impl Snapshot {
    pub fn process(&self, pid: u32) -> Option<&ProcessInfo> {
        self.by_pid.get(&pid).map(|&i| &self.processes[i])
    }

    pub fn disk(&self) -> Option<&DiskStats> {
        self.disks.first()
    }

    pub fn net(&self) -> Option<&NetStats> {
        self.nets.first()
    }

    pub fn gpu(&self) -> Option<&GpuStats> {
        self.gpus.first()
    }

    /// The value shown in the first series of a `History` ring.
    pub fn history_for(&self, page: usize) -> (&[f32], &[f32]) {
        match page {
            0 => (&self.history.cpu, &self.history.cpu),
            1 => (&self.history.mem, &self.history.mem),
            2 => (&self.history.disk, &self.history.disk),
            3 => (&self.history.net, &self.history.net),
            _ => (&self.history.gpu, &self.history.gpu),
        }
    }
}

pub struct Shared {
    pub generation: u64,
    pub snapshot: Arc<Snapshot>,
    pub dirty: bool,
}

pub struct Sampler {
    pub shared: Arc<Mutex<Shared>>,
    /// Sampling interval in milliseconds. `0` pauses sampling.
    pub interval_ms: Arc<AtomicU64>,
    pub stop: Arc<AtomicBool>,
    /// Ask the sampler to reload XDG autostart entries on its next tick.
    pub refresh_startup: Arc<AtomicBool>,
    /// Ask the sampler to refresh systemd services immediately.
    pub refresh_services: Arc<AtomicBool>,
    pub started: Arc<AtomicBool>,
}

impl Sampler {
    pub fn start(interval_ms: u64) -> Self {
        let shared = Arc::new(Mutex::new(Shared {
            generation: 0,
            snapshot: Arc::new(Snapshot::default()),
            dirty: false,
        }));
        let interval = Arc::new(AtomicU64::new(interval_ms));
        let stop = Arc::new(AtomicBool::new(false));
        let refresh_startup = Arc::new(AtomicBool::new(false));
        let refresh_services = Arc::new(AtomicBool::new(false));
        let started = Arc::new(AtomicBool::new(false));

        let sampler = Self {
            shared: shared.clone(),
            interval_ms: interval.clone(),
            stop: stop.clone(),
            refresh_startup: refresh_startup.clone(),
            refresh_services: refresh_services.clone(),
            started: started.clone(),
        };

        std::thread::Builder::new()
            .name("tm-sampler".into())
            .spawn(move || {
                let mut collector = procfs::Collector::new();
                let mut services_state = services::ServiceCache::new();
                let mut next_service_refresh = std::time::Instant::now();
                let mut first = true;
                let mut startup_cache: Vec<StartupApp> = Vec::new();
                while !stop.load(Ordering::Relaxed) {
                    let iv = interval.load(Ordering::Relaxed);
                    if iv == 0 {
                        std::thread::sleep(Duration::from_millis(100));
                        next_service_refresh = std::time::Instant::now();
                        continue;
                    }
                    let tick_start = std::time::Instant::now();
                    let mut snap = collector.sample(iv);
                    if refresh_startup.swap(false, Ordering::Relaxed) || first {
                        startup_cache = desktop::collect_startup_apps();
                    }
                    snap.startup = startup_cache.clone();
                    if next_service_refresh <= tick_start
                        || refresh_services.swap(false, Ordering::Relaxed)
                    {
                        services_state.refresh(&mut snap);
                        next_service_refresh = tick_start + Duration::from_secs(5);
                    } else {
                        services_state.apply(&mut snap);
                    }
                    let elapsed = tick_start.elapsed().as_secs_f32() * 1000.0;
                    snap.sample_ms = elapsed;
                    snap.speed_ms = iv;
                    {
                        let mut guard = shared.lock().unwrap();
                        guard.generation += 1;
                        snap.generation = guard.generation;
                        guard.snapshot = Arc::new(snap);
                        guard.dirty = true;
                    }
                    started.store(true, Ordering::Relaxed);
                    first = false;

                    // Sleep until the next tick, but wake quickly for pauses and refresh requests.
                    let deadline = tick_start + Duration::from_millis(iv);
                    loop {
                        if stop.load(Ordering::Relaxed) {
                            break;
                        }
                        if interval.load(Ordering::Relaxed) != iv {
                            break;
                        }
                        if refresh_startup.load(Ordering::Relaxed)
                            || refresh_services.load(Ordering::Relaxed)
                        {
                            break;
                        }
                        let now = std::time::Instant::now();
                        if now >= deadline {
                            break;
                        }
                        let remaining = deadline - now;
                        std::thread::sleep(remaining.min(Duration::from_millis(50)));
                    }
                }
            })
            .expect("spawn sampler thread");

        sampler
    }

    pub fn set_interval(&self, ms: u64) {
        self.interval_ms.store(ms, Ordering::Relaxed);
    }

    pub fn interval(&self) -> u64 {
        self.interval_ms.load(Ordering::Relaxed)
    }

    pub fn request_startup_refresh(&self) {
        self.refresh_startup.store(true, Ordering::Relaxed);
    }

    pub fn request_services_refresh(&self) {
        self.refresh_services.store(true, Ordering::Relaxed);
    }

    pub fn snapshot(&self) -> Arc<Snapshot> {
        self.shared.lock().unwrap().snapshot.clone()
    }

    /// Returns a fresh snapshot when the sampler produced a new one.
    pub fn take_if_dirty(&self) -> Option<Arc<Snapshot>> {
        let mut guard = self.shared.lock().unwrap();
        if guard.dirty {
            guard.dirty = false;
            Some(guard.snapshot.clone())
        } else {
            None
        }
    }
}

impl Drop for Sampler {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}
