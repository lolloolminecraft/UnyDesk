use chrono::{DateTime, Utc};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use sysinfo::{Disks, System};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogEntry {
    pub id: u64,
    pub timestamp: DateTime<Utc>,
    pub level: String,
    pub category: String,
    pub message: String,
    pub details: Option<String>,
}

pub struct LogRing {
    capacity: usize,
    next_id: u64,
    entries: VecDeque<LogEntry>,
}

impl LogRing {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(100),
            next_id: 1,
            entries: VecDeque::with_capacity(capacity.min(2048)),
        }
    }

    pub fn push(&mut self, level: &str, category: &str, message: impl Into<String>, details: Option<String>) {
        if self.entries.len() >= self.capacity {
            self.entries.pop_front();
        }
        let id = self.next_id;
        self.next_id += 1;
        self.entries.push_back(LogEntry {
            id,
            timestamp: Utc::now(),
            level: level.to_string(),
            category: category.to_string(),
            message: message.into(),
            details,
        });
    }

    pub fn list(&self, category: Option<&str>, limit: usize) -> Vec<LogEntry> {
        self.entries
            .iter()
            .rev()
            .filter(|e| category.map_or(true, |c| e.category.eq_ignore_ascii_case(c)))
            .take(limit)
            .cloned()
            .collect()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemMetrics {
    pub os_name: String,
    pub os_version: String,
    pub build_number: u32,
    pub is_windows_11: bool,
    pub cpu_brand: String,
    pub cpu_cores: usize,
    pub cpu_usage_percent: f32,
    pub total_memory_mb: u64,
    pub used_memory_mb: u64,
    pub disks: Vec<DiskInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiskInfo {
    pub name: String,
    pub mount_point: String,
    pub total_gb: f64,
    pub available_gb: f64,
}

pub struct TelemetryCollector {
    sys: Mutex<System>,
    cached: Mutex<Option<(std::time::Instant, SystemMetrics)>>,
}

impl TelemetryCollector {
    pub fn new() -> Self {
        let mut sys = System::new();
        sys.refresh_cpu_all();
        sys.refresh_cpu_usage();
        sys.refresh_memory();
        Self {
            sys: Mutex::new(sys),
            cached: Mutex::new(None),
        }
    }

    pub fn snapshot(&self) -> SystemMetrics {
        let mut cached = self.cached.lock();
        if let Some((time, value)) = cached.as_ref() {
            if time.elapsed().as_secs() < 5 { return value.clone(); }
        }
        let mut sys = self.sys.lock();
        sys.refresh_cpu_usage();
        sys.refresh_memory();

        let os_version = System::os_version().unwrap_or_else(|| "10.0".to_string());
        let build_number = parse_windows_build(&os_version);
        let is_windows_11 = build_number >= 22000;

        let cpu_brand = sys
            .cpus()
            .first()
            .map(|c| c.brand().trim().to_string())
            .unwrap_or_else(|| "Unknown CPU".to_string());

        let disks_list = Disks::new_with_refreshed_list();
        let disks = disks_list
            .iter()
            .map(|d| DiskInfo {
                name: d.name().to_string_lossy().to_string(),
                mount_point: d.mount_point().to_string_lossy().to_string(),
                total_gb: (d.total_space() as f64) / 1_073_741_824.0,
                available_gb: (d.available_space() as f64) / 1_073_741_824.0,
            })
            .collect();

        let metrics = SystemMetrics {
            os_name: System::name().unwrap_or_else(|| "Windows".to_string()),
            os_version,
            build_number,
            is_windows_11,
            cpu_brand,
            cpu_cores: sys.cpus().len(),
            cpu_usage_percent: sys.global_cpu_usage(),
            total_memory_mb: sys.total_memory() / (1024 * 1024),
            used_memory_mb: sys.used_memory() / (1024 * 1024),
            disks,
        };
        *cached = Some((std::time::Instant::now(), metrics.clone()));
        metrics
    }
}

fn parse_windows_build(ver: &str) -> u32 {
    // sysinfo formats Windows version like "11 (22631)" or "10.0.22631"
    for part in ver.split(|c: char| !c.is_ascii_digit()) {
        if let Ok(n) = part.parse::<u32>() {
            if n >= 10000 {
                return n;
            }
        }
    }
    0
}
