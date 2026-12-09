use std::sync::Mutex;

use serde::Serialize;
use sysinfo::{Disks, ProcessesToUpdate, System};
use tauri::State;

use crate::db::AppState;

pub struct PcState {
    pub sys: Mutex<Option<System>>,
}

impl Default for PcState {
    fn default() -> Self {
        Self { sys: Mutex::new(None) }
    }
}

#[derive(Serialize)]
pub struct DiskInfo {
    pub name: String,
    pub mount: String,
    pub total: u64,
    pub available: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PcMetrics {
    pub cpu: f32,
    pub cores: usize,
    pub mem_used: u64,
    pub mem_total: u64,
    pub disks: Vec<DiskInfo>,
    pub uptime: u64,
    pub processes: usize,
    pub platform: String,
}

impl PcMetrics {
    fn empty() -> Self {
        Self {
            cpu: 0.0,
            cores: 0,
            mem_used: 0,
            mem_total: 0,
            disks: Vec::new(),
            uptime: 0,
            processes: 0,
            platform: std::env::consts::OS.to_string(),
        }
    }
}

#[tauri::command]
pub async fn pc_metrics(state: State<'_, AppState>) -> Result<PcMetrics, String> {
    let mut guard = state.pc.sys.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() {
        *guard = System::new_all().ok();
    }
    let Some(sys) = guard.as_mut() else {
        return Ok(PcMetrics::empty());
    };
    sys.refresh_cpu_usage();
    sys.refresh_memory();
    sys.refresh_processes(ProcessesToUpdate::All, true);

    let disks = match Disks::new_with_refreshed_list() {
        Ok(disks) => disks
            .iter()
            .map(|d| DiskInfo {
                name: d.name().to_string_lossy().to_string(),
                mount: d.mount_point().to_string_lossy().to_string(),
                total: d.total_space(),
                available: d.available_space(),
            })
            .collect(),
        Err(_) => Vec::new(),
    };

    Ok(PcMetrics {
        cpu: sys.global_cpu_usage(),
        cores: sys.cpus().len(),
        mem_used: sys.used_memory(),
        mem_total: sys.total_memory(),
        disks,
        uptime: System::uptime().unwrap_or(0),
        processes: sys.processes().len(),
        platform: std::env::consts::OS.to_string(),
    })
}
