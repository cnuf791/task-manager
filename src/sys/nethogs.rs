use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Default)]
pub struct NetRate {
    pub send: f64,
    pub recv: f64,
}

pub struct NethogsSampler {
    latest: Arc<Mutex<HashMap<u32, NetRate>>>,
    last_update: Arc<Mutex<Instant>>,
    child: Child,
}

impl NethogsSampler {
    /// Returns `None` only if NetHogs is not installed or cannot be started at all.
    pub fn try_spawn() -> Option<Self> {
        // 1) Is nethogs installed?
        if Command::new("nethogs")
            .arg("-V")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_err()
        {
            return None;
        }

        // 2) Start the trace.
        let mut child = Command::new("nethogs")
            .args(["-t", "-d", "1"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;

        let stdout = child.stdout.take()?;
        let latest: Arc<Mutex<HashMap<u32, NetRate>>> = Arc::new(Mutex::new(HashMap::new()));
        let last_update = Arc::new(Mutex::new(Instant::now()));

        let latest2 = latest.clone();
        let last2 = last_update.clone();
        thread::Builder::new()
            .name("nethogs-parser".into())
            .spawn(move || {
                let reader = BufReader::new(stdout);
                let mut current: HashMap<u32, NetRate> = HashMap::new();
                for line in reader.lines().flatten() {
                    let line = line.trim();
                    if line.is_empty() {
                        continue;
                    }
                    // Any line means NetHogs is alive; refresh the timestamp.
                    *last2.lock().unwrap() = Instant::now();

                    if let Some((pid, rate)) = parse_trace_line(line) {
                        current.insert(pid, rate);
                    } else if line.starts_with("TOTAL") || line.starts_with("unknown") {
                        *latest2.lock().unwrap() = std::mem::take(&mut current);
                    }
                }
            })
            .ok()?;

        // 3) Give it a moment. If it died immediately (e.g. no CAP_NET_RAW),
        //    still return Some — the UI will show 0 B/s rather than "—".
        thread::sleep(Duration::from_millis(300));

        Some(Self {
            latest,
            last_update,
            child,
        })
    }

    /// Latest per-PID rates. Returns an empty map if NetHogs hasn't produced
    /// output yet, but `Some(...)` as long as the process is alive.
    pub fn snapshot(&self) -> Option<HashMap<u32, NetRate>> {
        // If the child exited, treat as unavailable.
        // We can't call try_wait without &mut, so we rely on staleness with
        // a generous timeout instead.
        if self.last_update.lock().unwrap().elapsed() > Duration::from_secs(10) {
            return None;
        }
        Some(self.latest.lock().unwrap().clone())
    }
}

impl Drop for NethogsSampler {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Parse one data line of `nethogs -t`:
/// `18303 kubuntu /snap/.../pingsender wlo1 1.499 1.334 kB/s`
fn parse_trace_line(line: &str) -> Option<(u32, NetRate)> {
    if line.starts_with("PID")
        || line.starts_with('?')
        || line.starts_with("TOTAL")
        || line.starts_with("unknown")
    {
        return None;
    }
    let f: Vec<&str> = line.split_whitespace().collect();
    if f.len() < 6 {
        return None;
    }
    let pid: u32 = f[0].parse().ok()?;
    let n = f.len();
    let unit_recv = f[n - 1];
    let val_recv: f64 = f[n - 2].parse().ok()?;
    let unit_sent = f[n - 3];
    let val_sent: f64 = f[n - 4].parse().ok()?;
    Some((
        pid,
        NetRate {
            send: val_sent * unit_mult(unit_sent),
            recv: val_recv * unit_mult(unit_recv),
        },
    ))
}

fn unit_mult(u: &str) -> f64 {
    match u {
        "B/s" => 1.0,
        "kB/s" | "KB/s" => 1_000.0,
        "MB/s" => 1_000_000.0,
        "GB/s" => 1_000_000_000.0,
        _ => 1.0,
    }
}
