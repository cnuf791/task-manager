//! `/proc` and `/sys` sampler. `Collector::sample` turns one pass over the
//! kernel's virtual filesystems into a complete `Snapshot`.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::Instant;

use super::desktop::{self, DesktopDb};
use super::nethogs::NethogsSampler;
use super::*;

#[derive(Clone)]
struct ProcStatic {
    exe: String,
    cmdline: String,
    description: String,
    user: String,
    uid: u32,
    group: ProcGroup,
    app_key: Option<String>,
    app_name: String,
    icon_hint: String,
    unit: String,
    cgroup: String,
    kernel_thread: bool,
}

struct StatInfo {
    comm: String,
    state: char,
    ppid: u32,
    utime: u64,
    stime: u64,
    priority: i32,
    nice: i32,
    threads: u32,
    starttime: u64,
}

struct ProcPrev {
    ticks: u64,
    start_time: u64,
    read_bytes: u64,
    write_bytes: u64,
    gpu_engines: Vec<(String, u64)>,
    gpu_mem: u64,
    handles: u32,
}

#[derive(Default, Clone)]
struct DiskPrev {
    reads: u64,
    sectors_read: u64,
    writes: u64,
    sectors_written: u64,
    io_ms: u64,
}

#[derive(Default)]
struct NetPrev {
    rx: u64,
    tx: u64,
}

struct PrevSample {
    at: Instant,
    cpu_total: u64,
    cpu_idle: u64,
    cores: Vec<(u64, u64)>,
    procs: HashMap<u32, ProcPrev>,
    disks: HashMap<String, DiskPrev>,
    nets: HashMap<String, NetPrev>,
    gpu_engines: HashMap<String, u64>,
}

struct DiskMeta {
    name: String,
    model: String,
    kind: String,
    capacity: u64,
    temp_path: Option<PathBuf>,
    is_system: bool,
}

struct NetMeta {
    name: String,
    display: String,
    kind: String,
    mac: String,
    link_speed_bps: u64,
}

struct GpuMeta {
    key: String,
    name: String,
    vendor: String,
    driver: String,
    pci: String,
    mem_total: u64,
}

/// One GPU row parsed from `nvidia-smi`. Unlike the DRM `fdinfo` counters,
/// this works with the proprietary NVIDIA driver and reports real utilization,
/// dedicated VRAM, temperature, clocks and power.
#[derive(Clone, Debug, Default)]
pub(crate) struct NvidiaGpu {
    pub(crate) pci: String,
    pub(crate) name: String,
    pub(crate) driver_version: String,
    pub(crate) util_gpu: f32,
    pub(crate) util_mem: f32,
    pub(crate) util_enc: f32,
    pub(crate) util_dec: f32,
    pub(crate) temp_c: Option<f32>,
    pub(crate) mem_used: u64,
    pub(crate) mem_total: u64,
    pub(crate) power_draw_w: Option<f32>,
    pub(crate) power_limit_w: Option<f32>,
    pub(crate) clock_core_mhz: Option<u32>,
    pub(crate) clock_mem_mhz: Option<u32>,
}

#[derive(Default, Clone, Copy, Debug)]
pub(crate) struct NvidiaProc {
    pub(crate) gpu_pct: f32,
    pub(crate) mem: u64,
    /// Busiest engine reported by `pmon` (e.g. "3D", "Video Decode").
    pub(crate) engine: &'static str,
}

pub struct Collector {
    clk_tck: f64,
    ncpu: usize,
    desktop: DesktopDb,
    users: HashMap<u32, String>,
    full_names: HashMap<u32, String>,
    admins: HashSet<String>,
    prev: Option<PrevSample>,
    static_cache: HashMap<(u32, u64), ProcStatic>,
    disks_meta: Vec<DiskMeta>,
    nets_meta: Vec<NetMeta>,
    gpus_meta: Vec<GpuMeta>,
    host: HostInfo,
    mem_total: u64,
    cpu_base_mhz: f32,
    cpu_max_mhz: f32,
    virtualization: bool,
    physical_cores: usize,
    sockets: usize,
    cpu_model: String,
    boot_time: u64,
    history: History,
    app_history: HashMap<String, AppHistoryEntry>,
    ticks: u64,
    started: Instant,
    cpu_caches: Vec<CacheInfo>,
    nethogs: Option<NethogsSampler>,
}

impl Collector {
    pub fn new() -> Self {
        let clk_tck = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
        let clk_tck = if clk_tck > 0 { clk_tck as f64 } else { 100.0 };
        let ncpu = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1);
        let desktop = DesktopDb::load();
        let (users, full_names, admins) = load_users();
        let mem_total = read_meminfo_raw().mem_total;
        let (cpu_model, physical_cores, sockets, virtualization, cpuinfo_max_mhz) = cpu_info();
        let cpu_caches = read_cpu_caches();
        let cpu_base_mhz = read_trim("/sys/devices/system/cpu/cpu0/cpufreq/base_frequency")
            .and_then(|v| v.parse::<f32>().ok())
            .map(|khz| khz / 1000.0)
            .unwrap_or(0.0);
        let cpu_max_mhz = cpuinfo_max_mhz;
        let boot_time = read_proc_stat_raw().btime;
        let disks_meta = discover_disks();
        let nets_meta = discover_nets();
        let gpus_meta = discover_gpus(mem_total);
        let host = HostInfo {
            hostname: read_trim("/etc/hostname").unwrap_or_else(|| "linux".into()),
            os_name: read_os_name(),
            kernel: read_trim("/proc/sys/kernel/osrelease").unwrap_or_default(),
            cpu_model: cpu_model.clone(),
            logical: ncpu,
            physical: physical_cores,
            mem_total,
            arch: std::env::consts::ARCH.to_string(),
            uptime_origin: boot_time,
        };
        let mut history = History::default();
        history.cpu_cores = vec![Vec::new(); ncpu];
        Self {
            clk_tck,
            ncpu,
            desktop,
            users,
            full_names,
            admins,
            prev: None,
            static_cache: HashMap::new(),
            disks_meta,
            nets_meta,
            gpus_meta,
            host,
            mem_total,
            cpu_base_mhz,
            cpu_max_mhz,
            virtualization,
            physical_cores,
            sockets,
            cpu_model,
            cpu_caches,
            boot_time,
            history,
            app_history: HashMap::new(),
            ticks: 0,
            started: Instant::now(),
            nethogs: NethogsSampler::try_spawn(),
        }
    }

    pub fn sample(&mut self, interval_ms: u64) -> Snapshot {
        self.ticks = self.ticks.wrapping_add(1);
        let now = Instant::now();
        let prev = self.prev.take();
        let prev_ref = prev.as_ref();
        let dt = prev_ref
            .map(|p| now.duration_since(p.at).as_secs_f64())
            .unwrap_or(0.0);
        let dt = dt.clamp(0.02, 3600.0);
        let have_prev = prev_ref.is_some();

        let mut snap = Snapshot::default();

        // ---------- CPU ----------
        let raw = read_proc_stat_raw();
        let (usage, per_core) = match prev_ref {
            Some(p) if raw.total >= p.cpu_total => {
                let dtot = raw.total - p.cpu_total;
                let didle = raw.idle.saturating_sub(p.cpu_idle).min(dtot);
                let usage = if dtot > 0 {
                    ((dtot - didle) as f64 / dtot as f64 * 100.0) as f32
                } else {
                    0.0
                };
                let mut per = Vec::with_capacity(raw.cores.len());
                for (i, &(t, idle)) in raw.cores.iter().enumerate() {
                    let v = match p.cores.get(i) {
                        Some(&(pt, pidx)) if t >= pt => {
                            let d = t - pt;
                            let di = idle.saturating_sub(pidx).min(d);
                            if d > 0 {
                                ((d - di) as f64 / d as f64 * 100.0) as f32
                            } else {
                                0.0
                            }
                        }
                        _ => 0.0,
                    };
                    per.push(v.clamp(0.0, 100.0));
                }
                (usage.clamp(0.0, 100.0), per)
            }
            _ => (0.0, vec![0.0; raw.cores.len()]),
        };
        let speed_mhz = read_cpu_speed_mhz(&raw.cores.len());
        let uptime_secs = read_trim("/proc/uptime")
            .and_then(|s| {
                s.split_whitespace()
                    .next()
                    .and_then(|v| v.parse::<f64>().ok())
            })
            .unwrap_or(0.0) as u64;
        let load_avg = read_trim("/proc/loadavg")
            .map(|s| {
                let mut it = s.split_whitespace();
                (
                    it.next().and_then(|v| v.parse().ok()).unwrap_or(0.0),
                    it.next().and_then(|v| v.parse().ok()).unwrap_or(0.0),
                    it.next().and_then(|v| v.parse().ok()).unwrap_or(0.0),
                )
            })
            .unwrap_or((0.0, 0.0, 0.0));

        // ---------- Memory ----------
        let mi = read_meminfo_raw();
        let total = mi.mem_total;
        let available = mi.mem_available.min(total);
        let used = total.saturating_sub(available);
        let cached = (mi.cached + mi.sreclaimable + mi.buffers).saturating_sub(mi.shmem);
        let cached = cached.min(available);
        let free = available.saturating_sub(cached);
        let mem = MemStats {
            total,
            used,
            available,
            cached,
            free,
            committed: mi.committed,
            commit_limit: mi.commit_limit.max(mi.committed),
            paged_pool: mi.sreclaimable,
            nonpaged_pool: (mi.slab.saturating_sub(mi.sreclaimable))
                + mi.kernel_stack
                + mi.page_tables
                + mi.vmalloc_used,
            swap_total: mi.swap_total,
            swap_used: mi.swap_total.saturating_sub(mi.swap_free),
            speed_mhz,
            slots_used: 0,
            slots_total: 0,
            used_pct: if total > 0 {
                used as f32 / total as f32 * 100.0
            } else {
                0.0
            },
        };

        // ---------- NVIDIA telemetry ----------
        let nvidia_gpus = if self.gpus_meta.iter().any(|m| m.vendor == "NVIDIA") {
            query_nvidia_gpus()
        } else {
            Vec::new()
        };
        let nvidia_procs = if nvidia_gpus.is_empty() {
            HashMap::new()
        } else {
            query_nvidia_processes()
        };

        // ---------- Processes ----------
        let pids = list_pids();
        let scan_gpu = !self.gpus_meta.is_empty();
        let mut processes: Vec<ProcessInfo> = Vec::with_capacity(pids.len());
        let mut new_prev_procs: HashMap<u32, ProcPrev> = HashMap::with_capacity(pids.len());
        let mut gpu_engine_totals: HashMap<String, u64> = HashMap::new();
        let mut gpu_proc_count = 0u32;

        let net_rates = self.nethogs.as_ref().and_then(|n| n.snapshot());
        let net_per_process = self.nethogs.is_some();

        for pid in pids {
            let Some(st) = parse_stat(pid) else { continue };
            let cache_key = (pid, st.starttime);
            let info = match self.static_cache.get(&cache_key) {
                Some(i) => i.clone(),
                None => {
                    let i = self.gather_static(pid, &st);
                    self.static_cache.insert(cache_key, i.clone());
                    i
                }
            };
            let (rss, private) = read_mem(pid);
            let (read_bytes, write_bytes) = read_io(pid);
            let (handles, engines, mut gpu_mem) = if scan_gpu {
                scan_fdinfo(pid)
            } else {
                (0, Vec::new(), 0)
            };
            let nvidia_proc = nvidia_procs.get(&pid).copied();
            if let Some(np) = nvidia_proc {
                gpu_mem = gpu_mem.saturating_add(np.mem);
            }

            let ticks = st.utime + st.stime;
            let mut cpu_pct = 0.0f32;
            let mut disk_read_rate = 0.0f64;
            let mut disk_write_rate = 0.0f64;
            let mut gpu_pct = 0.0f32;
            let mut gpu_engine = String::new();
            let mut prev_handles = handles;
            let mut gpu_mem_value = gpu_mem;
            if let Some(pp) = prev_ref.and_then(|p| p.procs.get(&pid)) {
                if pp.start_time == st.starttime && have_prev {
                    cpu_pct = ((ticks.saturating_sub(pp.ticks) as f64)
                        / self.clk_tck
                        / dt
                        / self.ncpu as f64
                        * 100.0) as f32;
                    disk_read_rate = read_bytes.saturating_sub(pp.read_bytes) as f64 / dt;
                    disk_write_rate = write_bytes.saturating_sub(pp.write_bytes) as f64 / dt;
                    if scan_gpu {
                        let mut best_pct = 0.0f32;
                        for (name, t) in &engines {
                            if let Some(prev_engine) =
                                pp.gpu_engines.iter().find(|(n, _)| n == name)
                            {
                                let d = t.saturating_sub(prev_engine.1) as f64;
                                let pct = (d / (dt * 1e9) * 100.0) as f32;
                                gpu_pct = gpu_pct.max(pct);
                                if pct > best_pct {
                                    best_pct = pct;
                                    gpu_engine = drm_engine_label(name);
                                }
                            }
                        }
                    } else {
                        prev_handles = pp.handles;
                        gpu_mem_value = pp.gpu_mem;
                    }
                }
            }
            if let Some(np) = nvidia_proc {
                gpu_pct = np.gpu_pct;
                if !np.engine.is_empty() {
                    gpu_engine = np.engine.to_string();
                }
            }
            if scan_gpu {
                for (name, t) in &engines {
                    *gpu_engine_totals.entry(name.clone()).or_insert(0) += *t;
                }
                if gpu_mem_value > 0 || !engines.is_empty() || gpu_pct > 0.0 {
                    gpu_proc_count += 1;
                }
            }

            let suspended = st.state == 'T' || st.state == 't';
            let efficiency = st.nice >= 19;
            let status = match st.state {
                'R' => "Running",
                'S' => "Sleeping",
                'D' => "Disk sleep",
                'T' | 't' => "Suspended",
                'Z' => "Zombie",
                'I' => "Idle",
                'X' | 'x' => "Dead",
                'P' => "Parked",
                _ => "Unknown",
            };
            let display_name = st.comm.clone();

            let (net_send_rate, net_recv_rate) = net_rates
                .as_ref()
                .and_then(|m| m.get(&pid).copied())
                .map(|r| (r.send, r.recv))
                .unwrap_or((0.0, 0.0));

            processes.push(ProcessInfo {
                pid,
                ppid: st.ppid,
                name: st.comm.clone(),
                display_name: display_name.clone(),
                exe: info.exe.clone(),
                cmdline: info.cmdline.clone(),
                description: info.description.clone(),
                user: info.user.clone(),
                uid: info.uid,
                state: st.state,
                status: status.to_string(),
                cpu_pct: cpu_pct.clamp(0.0, 100.0 * self.ncpu as f32),
                cpu_time_secs: ticks as f64 / self.clk_tck,
                memory: rss,
                private_memory: private.min(rss),
                disk_read_rate,
                disk_write_rate,
                disk_total: read_bytes + write_bytes,
                threads: st.threads,
                handles: prev_handles,
                net_send_rate,
                net_recv_rate,
                net_available: net_per_process,
                nice: st.nice,
                priority: st.priority,
                policy: String::new(),
                start_time: self.boot_time + (st.starttime as f64 / self.clk_tck) as u64,
                group: info.group,
                app_key: info.app_key.clone(),
                app_name: info.app_name.clone(),
                icon_hint: info.icon_hint.clone(),
                unit: info.unit.clone(),
                cgroup: info.cgroup.clone(),
                gpu_mem: gpu_mem_value,
                gpu_pct: gpu_pct.clamp(0.0, 100.0),
                gpu_engine,
                affinity: 0,
                ncpu: self.ncpu,
                suspended,
                efficiency,
                kernel_thread: info.kernel_thread,
                command_label: st.comm,
            });

            new_prev_procs.insert(
                pid,
                ProcPrev {
                    ticks,
                    start_time: st.starttime,
                    read_bytes,
                    write_bytes,
                    gpu_engines: engines,
                    gpu_mem: gpu_mem_value,
                    handles: prev_handles,
                },
            );
        }

        // ---------- Aggregates ----------
        let mut by_pid = HashMap::with_capacity(processes.len());
        let mut groups: HashMap<String, GroupStats> = HashMap::new();
        let mut user_map: HashMap<u32, UserStats> = HashMap::new();
        let mut threads_total = 0u32;
        let mut handles_total = 0u64;
        for (i, p) in processes.iter().enumerate() {
            by_pid.insert(p.pid, i);
            threads_total += p.threads;
            handles_total += p.handles as u64;
            if let Some(key) = &p.app_key {
                let g = groups.entry(key.clone()).or_insert_with(|| GroupStats {
                    key: key.clone(),
                    name: p.app_name.clone(),
                    icon_hint: p.icon_hint.clone(),
                    suspended: true,
                    efficiency: true,
                    ..Default::default()
                });
                g.cpu_pct += p.cpu_pct;
                g.memory += p.memory;
                g.disk_rate += p.disk_read_rate + p.disk_write_rate;
                g.net_send_rate += p.net_send_rate;
                g.net_recv_rate += p.net_recv_rate;
                g.gpu_pct += p.gpu_pct;
                g.gpu_mem += p.gpu_mem;
                if !p.gpu_engine.is_empty() && p.gpu_pct > g.gpu_engine_pct {
                    g.gpu_engine = p.gpu_engine.clone();
                    g.gpu_engine_pct = p.gpu_pct;
                }
                g.threads += p.threads;
                g.pids.push(p.pid);
                g.suspended &= p.suspended;
                g.efficiency &= p.efficiency;
                if g.command.is_empty() && p.pid == p.ppid {
                    g.command = p.cmdline.clone();
                }
            }
            let u = user_map.entry(p.uid).or_insert_with(|| UserStats {
                uid: p.uid,
                name: self
                    .users
                    .get(&p.uid)
                    .cloned()
                    .unwrap_or_else(|| p.user.clone()),
                full_name: self.full_names.get(&p.uid).cloned().unwrap_or_default(),
                is_admin: p.uid == 0 || self.admins.contains(&p.user),
                is_current: p.uid == unsafe { libc::getuid() },
                status: "Running".into(),
                ..Default::default()
            });
            u.processes += 1;
            u.cpu_pct += p.cpu_pct;
            u.memory += p.memory;
            u.disk_rate += p.disk_read_rate + p.disk_write_rate;
            u.top_cpu = u.top_cpu.max(p.cpu_pct);
            u.pids.push(p.pid);
        }
        for g in groups.values_mut() {
            g.pids.sort_by(|a, b| {
                let ca = by_pid.get(a).map(|&i| processes[i].cpu_pct).unwrap_or(0.0);
                let cb = by_pid.get(b).map(|&i| processes[i].cpu_pct).unwrap_or(0.0);
                cb.partial_cmp(&ca).unwrap_or(std::cmp::Ordering::Equal)
            });
            g.cpu_pct = g.cpu_pct.min(100.0);
            g.gpu_pct = g.gpu_pct.min(100.0);
        }
        let mut users: Vec<UserStats> = user_map.into_values().collect();
        for u in users.iter_mut() {
            u.pids.sort_by(|a, b| {
                let ca = by_pid.get(a).map(|&i| processes[i].cpu_pct).unwrap_or(0.0);
                let cb = by_pid.get(b).map(|&i| processes[i].cpu_pct).unwrap_or(0.0);
                cb.partial_cmp(&ca).unwrap_or(std::cmp::Ordering::Equal)
            });
            u.cpu_pct = u.cpu_pct.min(100.0);
        }
        users.sort_by(|a, b| {
            b.cpu_pct
                .partial_cmp(&a.cpu_pct)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| b.memory.cmp(&a.memory))
        });

        // ---------- Disks ----------
        let disk_raw = read_diskstats();
        let mut disks = Vec::with_capacity(self.disks_meta.len());
        let mut new_prev_disks = HashMap::new();
        let mut disk_active_total = 0.0f32;
        let mut disk_read_total = 0.0f64;
        let mut disk_write_total = 0.0f64;
        for meta in &self.disks_meta {
            let cur = disk_raw.get(&meta.name).cloned().unwrap_or_default();
            let mut read_rate = 0.0;
            let mut write_rate = 0.0;
            let mut read_iops = 0.0f32;
            let mut write_iops = 0.0f32;
            let mut active = 0.0f32;
            if let Some(p) = prev_ref.and_then(|p| p.disks.get(&meta.name)) {
                if have_prev {
                    read_rate = cur.sectors_read.saturating_sub(p.sectors_read) as f64 * 512.0 / dt;
                    write_rate =
                        cur.sectors_written.saturating_sub(p.sectors_written) as f64 * 512.0 / dt;
                    read_iops = (cur.reads.saturating_sub(p.reads) as f64 / dt) as f32;
                    write_iops = (cur.writes.saturating_sub(p.writes) as f64 / dt) as f32;
                    active =
                        (cur.io_ms.saturating_sub(p.io_ms) as f64 / (dt * 1000.0) * 100.0) as f32;
                }
            }
            let temp = meta
                .temp_path
                .as_ref()
                .and_then(|p| fs::read_to_string(p).ok())
                .and_then(|s| s.trim().parse::<f32>().ok())
                .map(|t| t / 1000.0);
            disk_active_total = disk_active_total.max(active.clamp(0.0, 100.0));
            disk_read_total += read_rate;
            disk_write_total += write_rate;
            disks.push(DiskStats {
                name: meta.name.clone(),
                model: meta.model.clone(),
                kind: meta.kind.clone(),
                read_rate,
                write_rate,
                read_iops,
                write_iops,
                active_pct: active.clamp(0.0, 100.0),
                capacity: meta.capacity,
                temperature_c: temp,
                is_system: meta.is_system,
            });
            new_prev_disks.insert(meta.name.clone(), cur);
        }

        // ---------- Network ----------
        let net_raw = read_netdev();
        let mut nets = Vec::with_capacity(self.nets_meta.len());
        let mut new_prev_nets = HashMap::new();
        let mut net_send_total = 0.0f64;
        let mut net_recv_total = 0.0f64;
        for (i, meta) in self.nets_meta.iter().enumerate() {
            let cur = net_raw.get(&meta.name).cloned().unwrap_or_default();
            let mut send_rate = 0.0;
            let mut recv_rate = 0.0;
            if let Some(p) = prev_ref.and_then(|p| p.nets.get(&meta.name)) {
                if have_prev {
                    send_rate = cur.1.saturating_sub(p.tx) as f64 / dt;
                    recv_rate = cur.0.saturating_sub(p.rx) as f64 / dt;
                }
            }
            let capacity = if meta.link_speed_bps > 0 {
                meta.link_speed_bps as f64
            } else {
                1_000_000_000.0
            };
            net_send_total += send_rate;
            net_recv_total += recv_rate;
            nets.push(NetStats {
                name: meta.name.clone(),
                display: meta.display.clone(),
                kind: meta.kind.clone(),
                send_rate,
                recv_rate,
                total_sent: cur.1,
                total_recv: cur.0,
                link_speed_bps: meta.link_speed_bps,
                ip: String::new(),
                mac: meta.mac.clone(),
                usage_pct: (((send_rate + recv_rate) / capacity * 100.0) as f32).clamp(0.0, 100.0),
                is_primary: i == 0,
            });
            new_prev_nets.insert(
                meta.name.clone(),
                NetPrev {
                    rx: cur.0,
                    tx: cur.1,
                },
            );
        }

        // ---------- GPU ----------
        let mut gpus = Vec::with_capacity(self.gpus_meta.len());
        let mut gpu_usage_total = 0.0f32;
        let mut gpu_mem_total = 0.0f32;
        for meta in &self.gpus_meta {
            let mut overall = 0.0f32;
            let mut engines: Vec<(String, f32)> = Vec::new();
            if let Some(p) = prev_ref {
                for (name, &cur) in &gpu_engine_totals {
                    let prev_val = p.gpu_engines.get(name).copied().unwrap_or(0);
                    let d = cur.saturating_sub(prev_val) as f64;
                    let pct = ((d / (dt * 1e9) * 100.0) as f32).clamp(0.0, 100.0);
                    overall = overall.max(pct);
                    engines.push((name.clone(), pct));
                }
            } else {
                for name in gpu_engine_totals.keys() {
                    engines.push((name.clone(), 0.0));
                }
            }
            engines.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
            let mut name = meta.name.clone();
            let mut driver = meta.driver.clone();
            let mut mem_used: u64 = processes.iter().map(|p| p.gpu_mem).sum();
            let mut mem_total = meta.mem_total;
            let mut temperature_c = None;
            let mut power_draw_w = None;
            let mut power_limit_w = None;
            let mut clock_core_mhz = None;
            let mut clock_mem_mhz = None;
            if let Some(nv) = match_nvidia_gpu(&nvidia_gpus, meta) {
                overall = nv.util_gpu.clamp(0.0, 100.0);
                engines = vec![
                    ("graphics".to_string(), nv.util_gpu),
                    ("memory".to_string(), nv.util_mem),
                    ("encoder".to_string(), nv.util_enc),
                    ("decoder".to_string(), nv.util_dec),
                ];
                name = nv.name.clone();
                if !nv.driver_version.is_empty() {
                    driver = if driver.is_empty() {
                        nv.driver_version.clone()
                    } else {
                        format!("{} {}", driver, nv.driver_version)
                    };
                }
                mem_used = nv.mem_used;
                mem_total = nv.mem_total.max(1);
                temperature_c = nv.temp_c;
                power_draw_w = nv.power_draw_w;
                power_limit_w = nv.power_limit_w;
                clock_core_mhz = nv.clock_core_mhz;
                clock_mem_mhz = nv.clock_mem_mhz;
            }
            gpu_usage_total = gpu_usage_total.max(overall);
            gpu_mem_total = gpu_mem_total.max(mem_used as f32);
            gpus.push(GpuStats {
                key: meta.key.clone(),
                name,
                vendor: meta.vendor.clone(),
                driver,
                pci: meta.pci.clone(),
                usage_pct: overall,
                mem_used,
                mem_total,
                temperature_c,
                power_draw_w,
                power_limit_w,
                clock_core_mhz,
                clock_mem_mhz,
                engines,
                processes: gpu_proc_count,
            });
        }

        // ---------- App history ----------
        if have_prev {
            for (key, g) in &groups {
                let e = self
                    .app_history
                    .entry(key.clone())
                    .or_insert_with(|| AppHistoryEntry {
                        key: key.clone(),
                        name: g.name.clone(),
                        icon_hint: g.icon_hint.clone(),
                        first_seen: self.started.elapsed().as_secs(),
                        ..Default::default()
                    });
                e.name = g.name.clone();
                e.icon_hint = g.icon_hint.clone();
                e.cpu_time_secs += g.cpu_pct as f64 / 100.0 * self.ncpu as f64 * dt;
                e.current_cpu = g.cpu_pct;
                e.memory = g.memory;
                e.processes = g.pids.len() as u32;
            }
            for e in self.app_history.values_mut() {
                if !groups.contains_key(&e.key) {
                    e.current_cpu = 0.0;
                    e.memory = 0;
                    e.processes = 0;
                }
            }
            if self.app_history.len() > 300 {
                let mut entries: Vec<(String, f64)> = self
                    .app_history
                    .iter()
                    .map(|(k, v)| (k.clone(), v.cpu_time_secs))
                    .collect();
                entries.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
                let keep: HashSet<String> = entries.into_iter().take(200).map(|(k, _)| k).collect();
                self.app_history.retain(|k, _| keep.contains(k));
            }
        }
        let mut app_history: Vec<AppHistoryEntry> = self.app_history.values().cloned().collect();
        app_history.sort_by(|a, b| {
            b.cpu_time_secs
                .partial_cmp(&a.cpu_time_secs)
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        // ---------- History ----------
        if have_prev {
            push_series(&mut self.history.cpu, usage);
            push_series(&mut self.history.mem, mem.used_pct);
            push_series(&mut self.history.disk, disk_active_total);
            push_series(&mut self.history.disk_read, disk_read_total as f32);
            push_series(&mut self.history.disk_write, disk_write_total as f32);
            push_series(
                &mut self.history.net,
                (net_send_total + net_recv_total) as f32,
            );
            push_series(&mut self.history.net_send, net_send_total as f32);
            push_series(&mut self.history.net_recv, net_recv_total as f32);
            push_series(&mut self.history.gpu, gpu_usage_total);
            push_series(&mut self.history.gpu_mem, gpu_mem_total);
            if self.history.cpu_cores.len() != per_core.len() {
                self.history.cpu_cores = vec![Vec::new(); per_core.len()];
            }
            for (i, v) in per_core.iter().enumerate() {
                push_series(&mut self.history.cpu_cores[i], *v);
            }
        }
        snap.history = self.history.clone();

        let cpu_stats = CpuStats {
            usage,
            per_core: per_core.clone(),
            speed_mhz,
            base_mhz: self.cpu_base_mhz,
            max_mhz: self.cpu_max_mhz,
            processes: processes.len() as u32,
            threads: threads_total,
            handles: handles_total.min(u32::MAX as u64) as u32,
            logical: self.ncpu,
            physical: if self.physical_cores > 0 {
                self.physical_cores
            } else {
                self.ncpu
            },
            sockets: self.sockets.max(1),
            uptime_secs,
            virtualization: self.virtualization,
            model: self.cpu_model.clone(),
            caches: self.cpu_caches.clone(),
            temperature_c: read_cpu_temp(),
        };

        snap.overview = Overview {
            processes: processes.len(),
            threads: threads_total,
            handles: handles_total.min(u32::MAX as u64) as u32,
            cpu_usage: usage,
            mem_pct: mem.used_pct,
            disk_pct: disk_active_total,
            net_rate: net_send_total + net_recv_total,
            gpu_pct: gpu_usage_total,
        };
        snap.net_per_process = net_per_process;
        snap.by_pid = by_pid;
        snap.groups = groups;
        snap.processes = processes;
        snap.cpu = cpu_stats;
        snap.mem = mem;
        snap.disks = disks;
        snap.nets = nets;
        snap.gpus = gpus;
        snap.users = users;
        snap.host = self.host.clone();
        snap.app_history = app_history;
        snap.startup = Vec::new();
        snap.load_avg = load_avg;
        snap.time_secs = self.started.elapsed().as_secs();
        snap.speed_ms = interval_ms;

        if self.ticks % 120 == 0 {
            let live: HashSet<u32> = snap.by_pid.keys().copied().collect();
            self.static_cache.retain(|(pid, _), _| live.contains(pid));
        }

        self.prev = Some(PrevSample {
            at: now,
            cpu_total: raw.total,
            cpu_idle: raw.idle,
            cores: raw.cores,
            procs: new_prev_procs,
            disks: new_prev_disks,
            nets: new_prev_nets,
            gpu_engines: gpu_engine_totals,
        });

        snap
    }

    fn gather_static(&self, pid: u32, st: &StatInfo) -> ProcStatic {
        let exe = fs::read_link(format!("/proc/{pid}/exe"))
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();
        let raw_cmd = fs::read(format!("/proc/{pid}/cmdline"))
            .map(|b| {
                String::from_utf8_lossy(&b)
                    .replace('\0', " ")
                    .trim()
                    .to_string()
            })
            .unwrap_or_default();
        let kernel_thread = exe.is_empty() && raw_cmd.is_empty();
        let cmdline = if raw_cmd.is_empty() {
            if exe.is_empty() {
                format!("[{}]", st.comm)
            } else {
                exe.clone()
            }
        } else {
            raw_cmd
        };
        let status = fs::read_to_string(format!("/proc/{pid}/status")).unwrap_or_default();
        let uid = status
            .lines()
            .find_map(|l| {
                l.strip_prefix("Uid:")
                    .and_then(|v| v.split_whitespace().next())
                    .and_then(|v| v.parse::<u32>().ok())
            })
            .unwrap_or(0);
        let user = self
            .users
            .get(&uid)
            .cloned()
            .unwrap_or_else(|| uid.to_string());
        let cgroup = fs::read_to_string(format!("/proc/{pid}/cgroup"))
            .ok()
            .and_then(|s| {
                s.lines()
                    .filter_map(|l| l.splitn(3, ':').nth(2))
                    .last()
                    .map(|p| p.trim().to_string())
            })
            .unwrap_or_default();
        let unit = cgroup.rsplit('/').next().unwrap_or("").to_string();
        let user_proc = uid >= 1000 || cgroup.contains("/user.slice/");

        let mut app: Option<(String, String, String, String)> = None;
        if user_proc {
            if let Some(found) = app_from_cgroup(&cgroup, &self.desktop) {
                if !is_background_helper(&found.0) {
                    app = Some(found);
                }
            } else if !exe.is_empty()
                && !unit_suggests_background_service(&cgroup)
                && unit != "init.scope"
            {
                if let Some(a) = self.desktop.lookup_exe(&exe) {
                    if a.is_gui() && !is_background_helper(&a.entry.id.to_lowercase()) {
                        app = Some((
                            format!("app:{}", a.entry.id.to_lowercase()),
                            a.name().to_string(),
                            format!("{} {}", a.icon(), a.entry.id).to_lowercase(),
                            a.comment().to_string(),
                        ));
                    }
                }
            }
        }

        match app {
            Some((key, name, icon_hint, description)) => ProcStatic {
                exe,
                cmdline,
                description,
                user,
                uid,
                group: ProcGroup::Apps,
                app_key: Some(key),
                app_name: name,
                icon_hint,
                unit,
                cgroup,
                kernel_thread,
            },
            None => ProcStatic {
                exe,
                cmdline,
                description: if kernel_thread {
                    "Linux kernel thread".to_string()
                } else {
                    String::new()
                },
                user,
                uid,
                group: if user_proc {
                    ProcGroup::Background
                } else {
                    ProcGroup::System
                },
                app_key: None,
                app_name: String::new(),
                icon_hint: String::new(),
                unit,
                cgroup,
                kernel_thread,
            },
        }
    }
}

// ---------------------------------------------------------------------------
// App identity from systemd cgroup paths
// ---------------------------------------------------------------------------

fn app_from_cgroup(cgroup: &str, db: &DesktopDb) -> Option<(String, String, String, String)> {
    let marker = "/app.slice/";
    let idx = cgroup.find(marker)?;
    let rest = &cgroup[idx + marker.len()..];
    let first = rest.split('/').next()?;
    if let Some(slice) = first.strip_suffix(".slice") {
        let raw = systemd_unescape(slice.strip_prefix("app-").unwrap_or(slice));
        return Some(resolve_app(db, &raw, &raw));
    }
    if let Some(scope) = first.strip_suffix(".scope") {
        let scope = &systemd_unescape(scope);
        if let Some(snap) = scope.strip_prefix("snap.") {
            let name = snap.split('.').next().unwrap_or(snap);
            return Some(resolve_app(db, &format!("snap:{name}"), name));
        }
        if let Some(fp) = scope.strip_prefix("app-flatpak-") {
            let id = strip_pid_suffix(fp);
            return Some(resolve_app(db, &id, &id));
        }
        if let Some(app) = scope.strip_prefix("app-") {
            let id0 = strip_pid_suffix(app);
            let id = id0.strip_prefix("gnome-").unwrap_or(&id0).to_string();
            return Some(resolve_app(db, &id, &id));
        }
    }
    None
}

/// Desktop entries that are session daemons / tray helpers rather than
/// windowed apps. Task Manager lists these under "Background processes".
fn is_background_helper(key: &str) -> bool {
    const HELPERS: &[&str] = &[
        "settingsdaemon",
        "at-spi",
        "evolution-alarm",
        "update-notifier",
        "gnome-session",
        "diskutility",
        "gnome-shell",
        "tracker",
        "goa",
        "gvfs",
        "portal",
        "ibus",
        "fcitx",
        "nm-applet",
        "deja-dup",
        "geoclue",
        "packagekit",
        "snap-userd",
        "ubuntu-report",
        "kerneloops",
        "gnome-keyring",
        "polkit",
        "orca",
        "initial-setup",
        "im-launch",
        "cliphist",
        "xdg-user-dirs",
        "gnome-software-service",
        "snapd",
    ];
    HELPERS.iter().any(|h| key.contains(h))
}

fn unit_suggests_background_service(cgroup: &str) -> bool {
    // Direct children of `user@1000.service` like update-notifier.service or
    // gnome-session-manager@ubuntu.service are daemons, not windowed apps.
    let unit = cgroup.rsplit('/').next().unwrap_or("");
    cgroup.contains("/user@") && (unit.ends_with(".service") || unit.starts_with("dbus-"))
}

/// systemd escapes characters in unit names (`\x2d` for `-`). Decode them.
fn systemd_unescape(s: &str) -> String {
    if !s.contains("\\x") {
        return s.to_string();
    }
    let bytes = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 3 < bytes.len() && bytes[i + 1] == b'x' {
            let hex = &s[i + 2..i + 4];
            if let Ok(v) = u8::from_str_radix(hex, 16) {
                out.push(v);
                i += 4;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

fn strip_pid_suffix(s: &str) -> String {
    match s.rsplit_once('-') {
        Some((head, tail)) if !tail.is_empty() && tail.chars().all(|c| c.is_ascii_digit()) => {
            head.to_string()
        }
        _ => s.to_string(),
    }
}

fn resolve_app(db: &DesktopDb, id: &str, fallback: &str) -> (String, String, String, String) {
    if let Some(a) = db.lookup_id(id) {
        (
            format!("app:{}", a.entry.id.to_lowercase()),
            a.name().to_string(),
            format!("{} {}", a.icon(), a.entry.id).to_lowercase(),
            a.comment().to_string(),
        )
    } else {
        (
            format!("app:{}", id.to_lowercase()),
            desktop::pretty_app_name(fallback),
            fallback.to_lowercase(),
            String::new(),
        )
    }
}

// ---------------------------------------------------------------------------
// Low level readers
// ---------------------------------------------------------------------------

fn read_trim(path: &str) -> Option<String> {
    fs::read_to_string(path).ok().map(|s| s.trim().to_string())
}

fn list_pids() -> Vec<u32> {
    let mut out = Vec::with_capacity(512);
    if let Ok(rd) = fs::read_dir("/proc") {
        for e in rd.flatten() {
            if let Some(pid) = e.file_name().to_str().and_then(|s| s.parse::<u32>().ok()) {
                out.push(pid);
            }
        }
    }
    out
}

fn parse_stat(pid: u32) -> Option<StatInfo> {
    let s = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let open = s.find('(')?;
    let close = s.rfind(')')?;
    if close <= open {
        return None;
    }
    let comm = s[open + 1..close].to_string();
    let rest: Vec<&str> = s[close + 1..].split_whitespace().collect();
    Some(StatInfo {
        comm,
        state: rest.first()?.chars().next().unwrap_or('?'),
        ppid: rest.get(1)?.parse().ok()?,
        utime: rest.get(11)?.parse().unwrap_or(0),
        stime: rest.get(12)?.parse().unwrap_or(0),
        priority: rest.get(15)?.parse().unwrap_or(0),
        nice: rest.get(16)?.parse().unwrap_or(0),
        threads: rest.get(17)?.parse().unwrap_or(1),
        starttime: rest.get(19)?.parse().unwrap_or(0),
    })
}

fn parse_kb(v: &str) -> u64 {
    v.split_whitespace()
        .next()
        .and_then(|x| x.parse::<u64>().ok())
        .unwrap_or(0)
        * 1024
}

fn read_mem(pid: u32) -> (u64, u64) {
    let Ok(s) = fs::read_to_string(format!("/proc/{pid}/status")) else {
        return (0, 0);
    };
    let mut rss = 0;
    let mut anon = 0;
    let mut shmem = 0;
    for line in s.lines() {
        if let Some(v) = line.strip_prefix("VmRSS:") {
            rss = parse_kb(v);
        } else if let Some(v) = line.strip_prefix("RssAnon:") {
            anon = parse_kb(v);
        } else if let Some(v) = line.strip_prefix("RssShmem:") {
            shmem = parse_kb(v);
        }
    }
    (rss, anon + shmem)
}

fn read_io(pid: u32) -> (u64, u64) {
    let Ok(s) = fs::read_to_string(format!("/proc/{pid}/io")) else {
        return (0, 0);
    };
    let mut r = 0;
    let mut w = 0;
    for line in s.lines() {
        if let Some(v) = line.strip_prefix("read_bytes:") {
            r = v.trim().parse().unwrap_or(0);
        } else if let Some(v) = line.strip_prefix("write_bytes:") {
            w = v.trim().parse().unwrap_or(0);
        }
    }
    (r, w)
}

/// Count open file descriptors and collect DRM engine/memory counters from
/// `fdinfo` for every /dev/dri file descriptor of the process.
fn scan_fdinfo(pid: u32) -> (u32, Vec<(String, u64)>, u64) {
    let dir = format!("/proc/{pid}/fd");
    let Ok(rd) = fs::read_dir(&dir) else {
        return (0, Vec::new(), 0);
    };
    let mut handles = 0u32;
    let mut drm_fds: Vec<String> = Vec::new();
    for e in rd.flatten() {
        handles += 1;
        if let Ok(target) = fs::read_link(e.path()) {
            let t = target.to_string_lossy();
            if t.starts_with("/dev/dri/") {
                drm_fds.push(e.file_name().to_string_lossy().to_string());
            }
        }
    }
    if drm_fds.is_empty() {
        return (handles, Vec::new(), 0);
    }
    struct Client {
        engines: HashMap<String, u64>,
        /// region name (e.g. "vram0", "system0", "gtt") -> (resident bytes, total bytes)
        regions: HashMap<String, (u64, u64)>,
    }
    let mut clients: HashMap<String, Client> = HashMap::new();
    for fd in drm_fds {
        let Ok(info) = fs::read_to_string(format!("/proc/{pid}/fdinfo/{fd}")) else {
            continue;
        };
        if !info.contains("drm-") {
            continue;
        }
        let mut client_id = fd.clone();
        let mut parsed_engines: Vec<(String, u64)> = Vec::new();
        // (region, bytes, is_total)
        let mut parsed_regions: Vec<(String, u64, bool)> = Vec::new();
        for line in info.lines() {
            let Some((k, v)) = line.split_once(':') else {
                continue;
            };
            let v = v.trim();
            if k == "drm-client-id" {
                client_id = v.to_string();
            } else if let Some(engine) = k.strip_prefix("drm-engine-") {
                if engine.starts_with("capacity") {
                    continue;
                }
                if let Some(ns) = v
                    .split_whitespace()
                    .next()
                    .and_then(|x| x.parse::<u64>().ok())
                {
                    parsed_engines.push((engine.to_string(), ns));
                }
            } else {
                let (region, is_total) = if let Some(r) = k.strip_prefix("drm-resident-") {
                    (r, false)
                } else if let Some(r) = k.strip_prefix("drm-memory-") {
                    (r, false)
                } else if let Some(r) = k.strip_prefix("drm-total-") {
                    (r, true)
                } else {
                    continue;
                };
                let mut it = v.split_whitespace();
                let Some(num) = it.next().and_then(|x| x.parse::<u64>().ok()) else {
                    continue;
                };
                let mult = match it.next() {
                    Some("KiB") | Some("kB") | Some("KB") | None => 1024,
                    Some("MiB") | Some("MB") => 1024 * 1024,
                    Some("GiB") | Some("GB") => 1024 * 1024 * 1024,
                    Some("B") => 1,
                    _ => 1024,
                };
                parsed_regions.push((region.to_string(), num.saturating_mul(mult), is_total));
            }
        }
        let c = clients.entry(client_id).or_insert_with(|| Client {
            engines: HashMap::new(),
            regions: HashMap::new(),
        });
        for (name, ns) in parsed_engines {
            let e = c.engines.entry(name).or_insert(0);
            if ns > *e {
                *e = ns;
            }
        }
        for (region, bytes, is_total) in parsed_regions {
            let e = c.regions.entry(region).or_insert((0, 0));
            if is_total {
                e.1 = e.1.max(bytes);
            } else {
                e.0 = e.0.max(bytes);
            }
        }
    }
    let mut engines: HashMap<String, u64> = HashMap::new();
    let mut mem = 0u64;
    for c in clients.values() {
        for (name, ns) in &c.engines {
            *engines.entry(name.clone()).or_insert(0) += *ns;
        }
        // Prefer dedicated VRAM (vram*/local*); fall back to shared memory
        // (system*/gtt) for integrated GPUs.
        let (mut dedicated, mut shared) = (0u64, 0u64);
        for (region, (resident, total)) in &c.regions {
            let bytes = if *resident > 0 { *resident } else { *total };
            if region.starts_with("vram") || region.starts_with("local") {
                dedicated += bytes;
            } else {
                shared += bytes;
            }
        }
        mem += if dedicated > 0 { dedicated } else { shared };
    }
    let mut engines: Vec<(String, u64)> = engines.into_iter().collect();
    engines.sort_by(|a, b| a.0.cmp(&b.0));
    (handles, engines, mem)
}

struct ProcStatRaw {
    total: u64,
    idle: u64,
    cores: Vec<(u64, u64)>,
    btime: u64,
}

fn read_proc_stat_raw() -> ProcStatRaw {
    let mut out = ProcStatRaw {
        total: 0,
        idle: 0,
        cores: Vec::new(),
        btime: 0,
    };
    let Ok(text) = fs::read_to_string("/proc/stat") else {
        return out;
    };
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("cpu") {
            // Aggregate line: "cpu  user nice ..."; per-core: "cpu0 user nice ...".
            let (core, vals): (Option<usize>, Vec<u64>) =
                if rest.starts_with(|c: char| c.is_ascii_digit()) {
                    let mut it = rest.split_whitespace();
                    let idx = it.next().and_then(|v| v.parse::<usize>().ok());
                    (idx, it.filter_map(|v| v.parse::<u64>().ok()).collect())
                } else {
                    (
                        None,
                        rest.split_whitespace()
                            .filter_map(|v| v.parse::<u64>().ok())
                            .collect(),
                    )
                };
            if vals.len() < 4 {
                continue;
            }
            // user nice system idle iowait irq softirq steal [guest guest_nice]
            let upto = vals.len().min(8);
            let total: u64 = vals[..upto].iter().sum();
            let idle = vals[3] + vals.get(4).copied().unwrap_or(0);
            match core {
                Some(_) => out.cores.push((total, idle)),
                None => {
                    out.total = total;
                    out.idle = idle;
                }
            }
        } else if let Some(v) = line.strip_prefix("btime ") {
            out.btime = v.trim().parse().unwrap_or(0);
        }
    }
    out
}

#[derive(Default)]
struct MemInfoRaw {
    mem_total: u64,
    mem_available: u64,
    buffers: u64,
    cached: u64,
    sreclaimable: u64,
    shmem: u64,
    slab: u64,
    kernel_stack: u64,
    page_tables: u64,
    vmalloc_used: u64,
    committed: u64,
    commit_limit: u64,
    swap_total: u64,
    swap_free: u64,
}

fn read_meminfo_raw() -> MemInfoRaw {
    let mut m = MemInfoRaw::default();
    let Ok(text) = fs::read_to_string("/proc/meminfo") else {
        return m;
    };
    for line in text.lines() {
        let Some((k, v)) = line.split_once(':') else {
            continue;
        };
        match k {
            "MemTotal" => m.mem_total = parse_kb(v),
            "MemAvailable" => m.mem_available = parse_kb(v),
            "Buffers" => m.buffers = parse_kb(v),
            "Cached" => m.cached = parse_kb(v),
            "SReclaimable" => m.sreclaimable = parse_kb(v),
            "Shmem" => m.shmem = parse_kb(v),
            "Slab" => m.slab = parse_kb(v),
            "KernelStack" => m.kernel_stack = parse_kb(v),
            "PageTables" => m.page_tables = parse_kb(v),
            "VmallocUsed" => m.vmalloc_used = parse_kb(v),
            "Committed_AS" => m.committed = parse_kb(v),
            "CommitLimit" => m.commit_limit = parse_kb(v),
            "SwapTotal" => m.swap_total = parse_kb(v),
            "SwapFree" => m.swap_free = parse_kb(v),
            _ => {}
        }
    }
    if m.mem_available == 0 {
        m.mem_available = m.mem_total / 4;
    }
    m
}

fn read_cpu_speed_mhz(ncpu: &usize) -> f32 {
    let n = (*ncpu).max(1);
    let mut sum = 0.0f64;
    let mut found = 0u32;
    for cpu in 0..n {
        for path in [
            format!("/sys/devices/system/cpu/cpu{cpu}/cpufreq/scaling_cur_freq"),
            format!("/sys/devices/system/cpu/cpu{cpu}/cpufreq/cpuinfo_cur_freq"),
        ] {
            if let Some(v) = read_trim(&path).and_then(|s| s.parse::<f64>().ok()) {
                if v > 0.0 {
                    sum += v / 1000.0;
                    found += 1;
                    break;
                }
            }
        }
    }
    if found > 0 {
        return (sum / found as f64) as f32;
    }
    // Fallback: average "cpu MHz" from /proc/cpuinfo.
    if let Ok(text) = fs::read_to_string("/proc/cpuinfo") {
        let mut s = 0.0f64;
        let mut c = 0u32;
        for line in text.lines() {
            if let Some((k, v)) = line.split_once(':') {
                if k.trim() == "cpu MHz" {
                    if let Ok(mhz) = v.trim().parse::<f64>() {
                        s += mhz;
                        c += 1;
                    }
                }
            }
        }
        if c > 0 {
            return (s / c as f64) as f32;
        }
    }
    0.0
}

/// Read the CPU package temperature from sysfs (millidegrees → °C).
/// Prefers the package sensor (`x86_pkg_temp`, `coretemp`, `k10temp`,
/// `zenpower`) over `acpitz`, which often reports a bogus 27.8 °C.
fn read_cpu_temp() -> Option<f32> {
    const PREFERRED: &[&str] = &[
        "x86_pkg_temp",
        "coretemp",
        "k10temp",
        "zenpower",
        "cpu_thermal",
        "cpu",
    ];

    // 1) /sys/class/thermal/thermal_zone*
    if let Ok(rd) = fs::read_dir("/sys/class/thermal") {
        for e in rd.flatten() {
            let p = e.path();
            let Some(ty) = read_trim(&p.join("type").to_string_lossy()) else { continue };
            let ty_l = ty.to_ascii_lowercase();
            if PREFERRED.iter().any(|k| ty_l.contains(k)) {
                if let Some(raw) = read_trim(&p.join("temp").to_string_lossy())
                    .and_then(|s| s.parse::<f32>().ok())
                {
                    let c = raw / 1000.0;
                    if (0.0..=150.0).contains(&c) {
                        return Some(c);
                    }
                }
            }
        }
    }

    // 2) /sys/class/hwmon/hwmon* (coretemp / k10temp / zenpower)
    if let Ok(rd) = fs::read_dir("/sys/class/hwmon") {
        for e in rd.flatten() {
            let p = e.path();
            let name = read_trim(&p.join("name").to_string_lossy()).unwrap_or_default();
            let name_l = name.to_ascii_lowercase();
            if !matches!(name_l.as_str(), "coretemp" | "k10temp" | "zenpower" | "cpu_thermal") {
                continue;
            }
            let mut candidates: Vec<PathBuf> = Vec::new();
            if let Some(label) = read_trim(&p.join("temp1_label").to_string_lossy()) {
                if label.to_ascii_lowercase().contains("package") {
                    candidates.push(p.join("temp1_input"));
                }
            }
            for i in 1..=8 {
                candidates.push(p.join(format!("temp{i}_input")));
            }
            for f in candidates {
                if let Some(raw) = read_trim(&f.to_string_lossy())
                    .and_then(|s| s.parse::<f32>().ok())
                {
                    let c = raw / 1000.0;
                    if (0.0..=150.0).contains(&c) {
                        return Some(c);
                    }
                }
            }
        }
    }

    None
}

fn cpu_info() -> (String, usize, usize, bool, f32) {
    let text = fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
    let mut model = String::new();
    let mut cores_per_socket = 0usize;
    let mut phys_ids: HashSet<String> = HashSet::new();
    let mut core_pairs: HashSet<(String, String)> = HashSet::new();
    let mut virt = false;
    let mut max_mhz = 0.0f32;
    let mut last_phys = String::from("0");
    let mut last_core = String::from("0");
    for line in text.lines() {
        let Some((k, v)) = line.split_once(':') else {
            continue;
        };
        let (k, v) = (k.trim(), v.trim());
        match k {
            "model name" => {
                if model.is_empty() {
                    model = v.to_string();
                }
            }
            "cpu cores" => cores_per_socket = v.parse().unwrap_or(cores_per_socket),
            "physical id" => last_phys = v.to_string(),
            "core id" => last_core = v.to_string(),
            "cpu MHz" => {
                if let Ok(m) = v.parse::<f32>() {
                    max_mhz = max_mhz.max(m);
                }
            }
            "flags" | "Features" => {
                if v.split_whitespace().any(|f| f == "vmx" || f == "svm") {
                    virt = true;
                }
            }
            _ => {}
        }
        // Track core identities whenever either id changes.
        if k == "core id" || k == "physical id" {
            core_pairs.insert((last_phys.clone(), last_core.clone()));
            phys_ids.insert(last_phys.clone());
        }
    }
    let physical = core_pairs
        .len()
        .max(cores_per_socket * phys_ids.len().max(1));
    (model, physical, phys_ids.len().max(1), virt, max_mhz)
}

/// Read the CPU cache hierarchy from sysfs. Linux exposes one directory per
/// cache level/type under `/sys/devices/system/cpu/cpu0/cache/`.
fn read_cpu_caches() -> Vec<CacheInfo> {
    let mut out = Vec::new();
    let Ok(rd) = fs::read_dir("/sys/devices/system/cpu/cpu0/cache") else {
        return out;
    };
    let mut indices: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .map(|n| n.starts_with("index"))
                .unwrap_or(false)
        })
        .collect();
    indices.sort();
    for dir in indices {
        let level = read_trim(&dir.join("level").to_string_lossy())
            .and_then(|v| v.parse::<u8>().ok())
            .unwrap_or(0);
        if level == 0 {
            continue;
        }
        let kind = read_trim(&dir.join("type").to_string_lossy()).unwrap_or_default();
        // `size` looks like "32K", "512K", "12288K" — K = KiB.
        let size = read_trim(&dir.join("size").to_string_lossy())
            .and_then(|s| {
                let s = s.trim();
                if let Some(k) = s.strip_suffix('K').or_else(|| s.strip_suffix('k')) {
                    k.parse::<u64>().ok().map(|v| v * 1024)
                } else if let Some(m) = s.strip_suffix('M').or_else(|| s.strip_suffix('m')) {
                    m.parse::<u64>().ok().map(|v| v * 1024 * 1024)
                } else {
                    s.parse::<u64>().ok()
                }
            })
            .unwrap_or(0);
        if size == 0 {
            continue;
        }
        out.push(CacheInfo {
            level,
            kind,
            size,
        });
    }
    // Sort by level, then Data/Instruction/Unified so display order is stable.
    out.sort_by(|a, b| {
        a.level
            .cmp(&b.level)
            .then_with(|| a.kind.cmp(&b.kind))
    });
    out
}

fn read_os_name() -> String {
    if let Ok(text) = fs::read_to_string("/etc/os-release") {
        for line in text.lines() {
            if let Some(v) = line.strip_prefix("PRETTY_NAME=") {
                return v.trim().trim_matches('"').to_string();
            }
        }
    }
    "Linux".to_string()
}

fn load_users() -> (HashMap<u32, String>, HashMap<u32, String>, HashSet<String>) {
    let mut users = HashMap::new();
    let mut full = HashMap::new();
    if let Ok(text) = fs::read_to_string("/etc/passwd") {
        for line in text.lines() {
            let parts: Vec<&str> = line.split(':').collect();
            if parts.len() < 7 {
                continue;
            }
            let Ok(uid) = parts[2].parse::<u32>() else {
                continue;
            };
            users.insert(uid, parts[0].to_string());
            let gecos = parts[4].split(',').next().unwrap_or("").trim().to_string();
            if !gecos.is_empty() {
                full.insert(uid, gecos);
            }
        }
    }
    let mut admins = HashSet::new();
    if let Ok(text) = fs::read_to_string("/etc/group") {
        for line in text.lines() {
            let parts: Vec<&str> = line.split(':').collect();
            if parts.len() >= 4 && matches!(parts[0], "sudo" | "admin" | "wheel" | "adm") {
                for member in parts[3].split(',') {
                    if !member.is_empty() {
                        admins.insert(member.to_string());
                    }
                }
            }
        }
    }
    (users, full, admins)
}

fn read_diskstats() -> HashMap<String, DiskPrev> {
    let mut out = HashMap::new();
    let Ok(text) = fs::read_to_string("/proc/diskstats") else {
        return out;
    };
    for line in text.lines() {
        let f: Vec<&str> = line.split_whitespace().collect();
        if f.len() < 14 {
            continue;
        }
        let name = f[2].to_string();
        let p = |i: usize| f.get(i).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
        out.insert(
            name,
            DiskPrev {
                reads: p(3),
                sectors_read: p(5),
                writes: p(7),
                sectors_written: p(9),
                io_ms: p(12),
            },
        );
    }
    out
}

fn read_netdev() -> HashMap<String, (u64, u64)> {
    let mut out = HashMap::new();
    let Ok(text) = fs::read_to_string("/proc/net/dev") else {
        return out;
    };
    for line in text.lines().skip(2) {
        let Some((name, rest)) = line.split_once(':') else {
            continue;
        };
        let f: Vec<&str> = rest.split_whitespace().collect();
        if f.len() < 9 {
            continue;
        }
        let rx = f[0].parse::<u64>().unwrap_or(0);
        let tx = f[8].parse::<u64>().unwrap_or(0);
        out.insert(name.trim().to_string(), (rx, tx));
    }
    out
}

fn discover_disks() -> Vec<DiskMeta> {
    let mut names: Vec<String> = Vec::new();
    if let Ok(rd) = fs::read_dir("/sys/block") {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if ["loop", "ram", "zram", "sr", "fd", "dm-", "md", "nbd"]
                .iter()
                .any(|p| name.starts_with(p))
            {
                continue;
            }
            names.push(name);
        }
    }
    if names.is_empty() {
        names.push("sda".into());
    }
    names.sort();
    // Root block device.
    let mut root_dev = String::new();
    if let Ok(text) = fs::read_to_string("/proc/mounts") {
        for line in text.lines() {
            let f: Vec<&str> = line.split_whitespace().collect();
            if f.len() >= 2 && f[1] == "/" {
                root_dev = f[0].trim_start_matches("/dev/").to_string();
                break;
            }
        }
    }
    let system_disk = names
        .iter()
        .find(|n| root_dev.starts_with(n.as_str()))
        .cloned()
        .unwrap_or_else(|| names.first().cloned().unwrap_or_default());

    // NVMe temperature sensor (first hwmon named nvme).
    let mut nvme_temp: Option<PathBuf> = None;
    if let Ok(rd) = fs::read_dir("/sys/class/hwmon") {
        for e in rd.flatten() {
            let name =
                read_trim(&format!("{}/name", e.path().to_string_lossy())).unwrap_or_default();
            if (name == "nvme" || name == "drivetemp") && nvme_temp.is_none() {
                let p = e.path().join("temp1_input");
                if p.exists() {
                    nvme_temp = Some(p);
                }
            }
        }
    }

    let mut out = Vec::new();
    for name in names {
        let base = PathBuf::from("/sys/block").join(&name);
        let sys = base.join("device");
        let model = read_trim(&sys.join("model").to_string_lossy())
            .or_else(|| read_trim(&sys.join("name").to_string_lossy()))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                if name.starts_with("nvme") {
                    "NVMe".into()
                } else {
                    name.to_uppercase()
                }
            });
        let size_sectors = read_trim(&base.join("size").to_string_lossy())
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0);
        let rotational =
            read_trim(&base.join("queue/rotational").to_string_lossy()).unwrap_or_default();
        let kind = if name.starts_with("nvme") {
            "NVMe SSD"
        } else if rotational == "1" {
            "HDD"
        } else {
            "SSD"
        };
        let temp_path = if name.starts_with("nvme") {
            nvme_temp.clone()
        } else {
            None
        };
        out.push(DiskMeta {
            is_system: name == system_disk,
            name,
            model: model.split_whitespace().collect::<Vec<_>>().join(" "),
            kind: kind.to_string(),
            capacity: size_sectors * 512,
            temp_path,
        });
    }
    // System disk first.
    out.sort_by(|a, b| {
        b.is_system
            .cmp(&a.is_system)
            .then_with(|| a.name.cmp(&b.name))
    });
    out
}

fn discover_nets() -> Vec<NetMeta> {
    let mut physical: Vec<NetMeta> = Vec::new();
    let mut fallback: Vec<NetMeta> = Vec::new();
    let Ok(rd) = fs::read_dir("/sys/class/net") else {
        return physical;
    };
    let mut names: Vec<String> = rd
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    names.sort();
    for name in names {
        if name == "lo"
            || name.starts_with("docker")
            || name.starts_with("veth")
            || name.starts_with("br-")
            || name.starts_with("virbr")
            || name.starts_with("tun")
            || name.starts_with("tap")
            || name.starts_with("wg")
            || name.starts_with("zt")
            || name.starts_with("tailscale")
            || name.starts_with("wwan")
            || name.starts_with("sit")
            || name.starts_with("bond")
        {
            continue;
        }
        let kind = if name.starts_with("wl") {
            "Wi-Fi"
        } else if name.starts_with("ww") {
            "Cellular"
        } else if name.starts_with("en") || name.starts_with("eth") {
            "Ethernet"
        } else {
            "Other"
        };
        if kind == "Other" {
            continue;
        }
        let base = PathBuf::from("/sys/class/net").join(&name);
        let has_device = base.join("device").exists();
        let speed_mbps = read_trim(&base.join("speed").to_string_lossy())
            .and_then(|v| v.parse::<i64>().ok())
            .unwrap_or(-1);
        let link_speed_bps = if speed_mbps > 0 {
            speed_mbps as u64 * 1_000_000
        } else {
            0
        };
        let mac = read_trim(&base.join("address").to_string_lossy()).unwrap_or_default();
        let meta = NetMeta {
            name,
            display: kind.to_string(),
            kind: kind.to_string(),
            mac,
            link_speed_bps,
        };
        if has_device {
            physical.push(meta);
        } else {
            fallback.push(meta);
        }
    }
    if !physical.is_empty() {
        physical
    } else {
        fallback
    }
}

fn pci_name(vendor: &str, device: &str) -> Option<String> {
    let text = fs::read_to_string("/usr/share/misc/pci.ids").ok()?;
    let vend = vendor.trim_start_matches("0x").to_lowercase();
    let dev = device.trim_start_matches("0x").to_lowercase();
    let mut in_device = false;
    for line in text.lines() {
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        if !line.starts_with('\t') && !line.starts_with('C') {
            let id = line.split_whitespace().next().unwrap_or("");
            in_device = id.eq_ignore_ascii_case(&vend);
            continue;
        }
        if in_device && line.starts_with('\t') && !line.starts_with("\t\t") {
            let rest = line.trim_start_matches('\t');
            let mut it = rest.splitn(2, char::is_whitespace);
            let id = it.next().unwrap_or("");
            if id.eq_ignore_ascii_case(&dev) {
                let name = it.next().unwrap_or("").trim().to_string();
                if !name.is_empty() {
                    return Some(name);
                }
            }
        }
    }
    None
}

/// Normalise a PCI bus id (`00000000:01:00.0` from nvidia-smi, `0000:01:00.0`
/// from sysfs) to a comparable form.
pub(crate) fn normalize_pci_bus(s: &str) -> String {
    let s = s.trim().to_ascii_lowercase();
    let Some((domain, rest)) = s.split_once(':') else {
        return s;
    };
    let domain_num = u64::from_str_radix(domain, 16).unwrap_or(0);
    format!("{domain_num:04x}:{rest}")
}

fn match_nvidia_gpu<'a>(gpus: &'a [NvidiaGpu], meta: &GpuMeta) -> Option<&'a NvidiaGpu> {
    if gpus.is_empty() || meta.vendor != "NVIDIA" {
        return None;
    }
    let pci = normalize_pci_bus(&meta.pci);
    if !pci.is_empty() {
        if let Some(g) = gpus.iter().find(|g| normalize_pci_bus(&g.pci) == pci) {
            return Some(g);
        }
    }
    if gpus.len() == 1 { gpus.first() } else { None }
}

fn run_nvidia_smi(args: &[&str]) -> Option<String> {
    let out = Command::new("nvidia-smi").args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn csv_num(s: &str) -> Option<f64> {
    let s = s.trim();
    if s.is_empty() || s.starts_with('[') || s.eq_ignore_ascii_case("N/A") || s == "-" {
        return None;
    }
    s.parse::<f64>().ok()
}

const NVIDIA_GPU_QUERY_FULL: &[&str] = &[
    "--query-gpu=name,driver_version,pci.bus_id,utilization.gpu,utilization.memory,utilization.encoder,utilization.decoder,temperature.gpu,memory.used,memory.total,power.draw,power.limit,clocks.current.graphics,clocks.current.memory",
    "--format=csv,noheader,nounits",
];
const NVIDIA_GPU_QUERY_BASIC: &[&str] = &[
    "--query-gpu=name,driver_version,pci.bus_id,utilization.gpu,memory.used,memory.total,temperature.gpu",
    "--format=csv,noheader,nounits",
];

/// Parse `nvidia-smi --query-gpu=... --format=csv,noheader,nounits` output.
/// `full` selects the 14-column query; otherwise the 7-column fallback.
pub(crate) fn parse_nvidia_gpus(text: &str, full: bool) -> Vec<NvidiaGpu> {
    let mut out = Vec::new();
    for line in text.lines() {
        let f: Vec<&str> = line.split(',').map(str::trim).collect();
        if f.len() < 7 {
            continue;
        }
        let util_gpu = csv_num(f[3]).unwrap_or(0.0) as f32;
        let (
            util_mem,
            util_enc,
            util_dec,
            temp,
            mem_used_mib,
            mem_total_mib,
            power_draw,
            power_limit,
            clock_core,
            clock_mem,
        ) = if full && f.len() >= 14 {
            (
                csv_num(f[4]).unwrap_or(0.0) as f32,
                csv_num(f[5]).unwrap_or(0.0) as f32,
                csv_num(f[6]).unwrap_or(0.0) as f32,
                csv_num(f[7]),
                csv_num(f[8]).unwrap_or(0.0),
                csv_num(f[9]).unwrap_or(0.0),
                csv_num(f[10]).map(|v| v as f32),
                csv_num(f[11]).map(|v| v as f32),
                csv_num(f[12]).map(|v| v.max(0.0) as u32),
                csv_num(f[13]).map(|v| v.max(0.0) as u32),
            )
        } else {
            (
                0.0,
                0.0,
                0.0,
                csv_num(f[6]),
                csv_num(f[4]).unwrap_or(0.0),
                csv_num(f[5]).unwrap_or(0.0),
                None,
                None,
                None,
                None,
            )
        };
        out.push(NvidiaGpu {
            pci: normalize_pci_bus(f[2]),
            name: f[0].to_string(),
            driver_version: f[1].to_string(),
            util_gpu: util_gpu.clamp(0.0, 100.0),
            util_mem: util_mem.clamp(0.0, 100.0),
            util_enc: util_enc.clamp(0.0, 100.0),
            util_dec: util_dec.clamp(0.0, 100.0),
            temp_c: temp.map(|v| v as f32),
            mem_used: (mem_used_mib.max(0.0) * 1024.0 * 1024.0) as u64,
            mem_total: (mem_total_mib.max(0.0) * 1024.0 * 1024.0) as u64,
            power_draw_w: power_draw,
            power_limit_w: power_limit,
            clock_core_mhz: clock_core,
            clock_mem_mhz: clock_mem,
        });
    }
    out
}

/// Parse `nvidia-smi --query-compute-apps=pid,used_gpu_memory` rows (MiB).
pub(crate) fn parse_nvidia_compute_apps(text: &str, out: &mut HashMap<u32, NvidiaProc>) {
    for line in text.lines() {
        let mut parts = line.split(',').map(str::trim);
        let (Some(pid), Some(mem)) = (parts.next(), parts.next()) else {
            continue;
        };
        let Ok(pid) = pid.parse::<u32>() else {
            continue;
        };
        let Some(mib) = csv_num(mem) else { continue };
        let e = out.entry(pid).or_default();
        e.mem = e.mem.max((mib.max(0.0) * 1024.0 * 1024.0) as u64);
    }
}

/// Parse `nvidia-smi pmon -c 1` rows. The columns are
/// `gpu pid type sm% mem% enc% dec% jpg% ofa% command...`; `-` means idle.
pub(crate) fn parse_nvidia_pmon(text: &str, out: &mut HashMap<u32, NvidiaProc>) {
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let f: Vec<&str> = line.split_whitespace().collect();
        if f.len() < 7 {
            continue;
        }
        let Ok(pid) = f[1].parse::<u32>() else {
            continue;
        };
        let pct = |ix: usize| -> f32 {
            f.get(ix)
                .and_then(|v| csv_num(v))
                .unwrap_or(0.0)
                .clamp(0.0, 100.0) as f32
        };
        let kind = f[2];
        let sm = pct(3);
        let sm_label = if kind.contains('G') { "3D" } else { "Compute" };
        let engines = [
            (sm_label, sm),
            ("Video Encode", pct(5)),
            ("Video Decode", pct(6)),
            ("JPEG", pct(7)),
            ("Optical Flow", pct(8)),
        ];
        let mut best = ("", 0.0f32);
        for (label, value) in engines {
            if value > best.1 {
                best = (label, value);
            }
        }
        let e = out.entry(pid).or_default();
        e.gpu_pct = e.gpu_pct.max(sm);
        if best.1 > 0.0 {
            e.engine = best.0;
        }
    }
}
/// Parse `nvidia-smi pmon -s m -c 1`. Columns are located via the header line;
/// the following unit line (`# Idx # C+G MB ...`) is ignored.
pub(crate) fn parse_nvidia_pmon_mem(text: &str, out: &mut HashMap<u32, NvidiaProc>) {
    let mut pid_ix: Option<usize> = None;
    let mut fb_ix: Option<usize> = None;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(h) = line.strip_prefix('#') {
            let cols: Vec<&str> = h.split_whitespace().collect();
            if let (Some(p), Some(f)) = (
                cols.iter().position(|c| *c == "pid"),
                cols.iter().position(|c| *c == "fb"),
            ) {
                pid_ix = Some(p);
                fb_ix = Some(f);
            }
            continue;
        }
        let (Some(pi), Some(fi)) = (pid_ix, fb_ix) else {
            continue;
        };
        let f: Vec<&str> = line.split_whitespace().collect();
        let (Some(pid), Some(mib)) = (
            f.get(pi).and_then(|v| v.parse::<u32>().ok()),
            f.get(fi).and_then(|v| csv_num(v)),
        ) else {
            continue;
        };
        let e = out.entry(pid).or_default();
        e.mem = e.mem.max((mib.max(0.0) * 1024.0 * 1024.0) as u64);
    }
}

/// Human-friendly GPU engine name for a DRM `fdinfo` engine key.
fn drm_engine_label(name: &str) -> String {
    match name.to_ascii_lowercase().as_str() {
        "render" => "3D".into(),
        "copy" => "Copy".into(),
        "video" => "Video Decode".into(),
        "video-enhance" => "Video Enhance".into(),
        "compute" => "Compute".into(),
        other => {
            let mut chars = other.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => "GPU".into(),
            }
        }
    }
}

fn query_nvidia_gpus() -> Vec<NvidiaGpu> {
    if let Some(text) = run_nvidia_smi(NVIDIA_GPU_QUERY_FULL) {
        let parsed = parse_nvidia_gpus(&text, true);
        if !parsed.is_empty() {
            return parsed;
        }
    }
    run_nvidia_smi(NVIDIA_GPU_QUERY_BASIC)
        .map(|text| parse_nvidia_gpus(&text, false))
        .unwrap_or_default()
}

fn query_nvidia_processes() -> HashMap<u32, NvidiaProc> {
    let mut out: HashMap<u32, NvidiaProc> = HashMap::new();
    if let Some(text) = run_nvidia_smi(&[
        "--query-compute-apps=pid,used_gpu_memory",
        "--format=csv,noheader,nounits",
    ]) {
        parse_nvidia_compute_apps(&text, &mut out);
    }
    if let Some(text) = run_nvidia_smi(&["pmon", "-c", "1"]) {
        parse_nvidia_pmon(&text, &mut out);
    }
    if let Some(text) = run_nvidia_smi(&["pmon", "-s", "m", "-c", "1"]) {
        parse_nvidia_pmon_mem(&text, &mut out);
    }
    out
}

fn discover_gpus(mem_total: u64) -> Vec<GpuMeta> {
    let mut out = Vec::new();
    let Ok(rd) = fs::read_dir("/sys/class/drm") else {
        return out;
    };
    let mut cards: Vec<String> = rd
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n.starts_with("card") && n[4..].chars().all(|c| c.is_ascii_digit()))
        .collect();
    cards.sort_by_key(|n| n[4..].parse::<u32>().unwrap_or(0));
    for (i, card) in cards.iter().enumerate() {
        let dev = PathBuf::from("/sys/class/drm").join(card).join("device");
        let vendor_id = read_trim(&dev.join("vendor").to_string_lossy()).unwrap_or_default();
        let device_id = read_trim(&dev.join("device").to_string_lossy()).unwrap_or_default();
        if vendor_id.is_empty() {
            continue;
        }
        let vendor = match vendor_id.as_str() {
            "0x8086" => "Intel",
            "0x1002" | "0x1022" => "AMD",
            "0x10de" => "NVIDIA",
            "0x1af4" => "Virtio",
            _ => "GPU",
        };
        let driver = fs::read_link(dev.join("driver"))
            .ok()
            .and_then(|p| p.file_name().map(|s| s.to_string_lossy().to_string()))
            .unwrap_or_default();
        let uevent = fs::read_to_string(dev.join("uevent")).unwrap_or_default();
        let pci = uevent
            .lines()
            .find_map(|l| l.strip_prefix("PCI_SLOT_NAME="))
            .unwrap_or("")
            .to_string();
        let name = pci_name(&vendor_id, &device_id).unwrap_or_else(|| {
            if vendor == "Intel" {
                "Intel(R) Graphics".to_string()
            } else {
                format!("{vendor} Graphics")
            }
        });
        out.push(GpuMeta {
            key: format!("gpu{i}"),
            name,
            vendor: vendor.to_string(),
            driver,
            pci,
            mem_total: mem_total / 2,
        });
    }
    out
}
