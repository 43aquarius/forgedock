pub mod pc;
pub use pc::*;

use anyhow::{anyhow, bail, Context, Result};
use bollard::{
    container::{
        ListContainersOptions, LogsOptions, RemoveContainerOptions, RestartContainerOptions,
        StartContainerOptions, StopContainerOptions,
    },
    Docker,
};
use futures_util::StreamExt;
use serde_json::{json, Value};
use sysinfo::{Disks, System};

/// Collect host CPU, memory, disk, uptime, and top process metrics.
pub async fn exec_ops_sys_info(args: &Value) -> Result<String> {
    let top_n = args
        .get("top_processes")
        .and_then(|v| v.as_u64())
        .unwrap_or(5)
        .min(20) as usize;

    let report = tokio::task::spawn_blocking(move || collect_sys_info(top_n))
        .await
        .context("Failed to join sysinfo task")?;

    Ok(serde_json::to_string_pretty(&report)?)
}

pub fn collect_sys_info(top_n: usize) -> Value {
    let mut sys = System::new_all();
    sys.refresh_all();

    let total_mem_mb = sys.total_memory() / (1024 * 1024);
    let used_mem_mb = sys.used_memory() / (1024 * 1024);
    let avail_mem_mb = sys.available_memory() / (1024 * 1024);
    let mem_pct = if total_mem_mb > 0 {
        ((used_mem_mb as f64 / total_mem_mb as f64) * 1000.0).round() / 10.0
    } else {
        0.0
    };

    let load = System::load_average();

    let disks = Disks::new_with_refreshed_list();
    let disk_list: Vec<Value> = disks
        .iter()
        .map(|d| {
            let total_gb = (d.total_space() as f64 / 1_073_741_824.0 * 10.0).round() / 10.0;
            let avail_gb = (d.available_space() as f64 / 1_073_741_824.0 * 10.0).round() / 10.0;
            let used_pct = if d.total_space() > 0 {
                (((d.total_space() - d.available_space()) as f64 / d.total_space() as f64) * 1000.0)
                    .round()
                    / 10.0
            } else {
                0.0
            };
            json!({
                "name": d.name().to_string_lossy(),
                "mount_point": d.mount_point().to_string_lossy(),
                "fs": d.file_system().to_string_lossy(),
                "total_gb": total_gb,
                "available_gb": avail_gb,
                "usage_pct": used_pct,
            })
        })
        .collect();

    let mut procs: Vec<(u32, String, f32, u64)> = sys
        .processes()
        .iter()
        .map(|(pid, p)| {
            (
                pid.as_u32(),
                p.name().to_string_lossy().into_owned(),
                p.cpu_usage(),
                p.memory() / (1024 * 1024),
            )
        })
        .collect();
    procs.sort_by(|a, b| {
        b.3.cmp(&a.3)
            .then_with(|| b.2.partial_cmp(&a.2).unwrap_or(std::cmp::Ordering::Equal))
    });
    let top_procs: Vec<Value> = procs
        .into_iter()
        .take(top_n)
        .map(|(pid, name, cpu, mem_mb)| {
            json!({
                "pid": pid,
                "name": name,
                "cpu_pct": (cpu * 10.0).round() / 10.0,
                "mem_mb": mem_mb,
            })
        })
        .collect();

    json!({
        "hostname": System::host_name().unwrap_or_else(|| "unknown".into()),
        "os_name": System::name().unwrap_or_else(|| std::env::consts::OS.into()),
        "os_version": System::os_version().unwrap_or_default(),
        "kernel_version": System::kernel_version().unwrap_or_default(),
        "arch": std::env::consts::ARCH,
        "uptime_sec": System::uptime(),
        "cpu": {
            "cores": sys.cpus().len(),
            "global_usage_pct": (sys.global_cpu_usage() * 10.0).round() / 10.0,
            "load_avg": [
                (load.one * 100.0).round() / 100.0,
                (load.five * 100.0).round() / 100.0,
                (load.fifteen * 100.0).round() / 100.0
            ]
        },
        "memory": {
            "total_mb": total_mem_mb,
            "used_mb": used_mem_mb,
            "available_mb": avail_mem_mb,
            "usage_pct": mem_pct,
            "swap_total_mb": sys.total_swap() / (1024 * 1024),
            "swap_used_mb": sys.used_swap() / (1024 * 1024),
        },
        "disks": disk_list,
        "top_processes": top_procs,
    })
}

fn format_docker_error(op: &str, err: bollard::errors::Error) -> anyhow::Error {
    let raw = err.to_string();
    let lower = raw.to_lowercase();
    if lower.contains("no such file")
        || lower.contains("cannot find the file")
        || lower.contains("os error 2")
        || lower.contains("connection refused")
        || lower.contains("pipe")
        || lower.contains("connect error")
        || lower.contains("error trying to connect")
        || lower.contains("client error (connect)")
    {
        anyhow!(
            "[DOCKER_NOT_RUNNING] Failed to {}: local Docker daemon/pipe is not reachable ({}). Start Docker Desktop (Windows/macOS) or run `sudo systemctl start docker` (Linux).",
            op,
            raw
        )
    } else if lower.contains("permission denied") || lower.contains("access is denied") || lower.contains("os error 5") || lower.contains("os error 13") {
        anyhow!(
            "[DOCKER_PERMISSION_DENIED] Failed to {}: insufficient permissions to access Docker socket/pipe ({}). Add your user to the `docker` group or run with appropriate privileges.",
            op,
            raw
        )
    } else {
        anyhow!("[DOCKER_ERROR] Failed to {}: {}", op, raw)
    }
}

fn connect_docker() -> Result<Docker> {
    Docker::connect_with_local_defaults()
        .map_err(|e| format_docker_error("initialize Docker client", e))
}

/// List Docker containers (running or all).
pub async fn exec_ops_docker_ps(args: &Value) -> Result<String> {
    let all = args.get("all").and_then(|v| v.as_bool()).unwrap_or(false);
    let docker = connect_docker()?;
    let containers = docker
        .list_containers(Some(ListContainersOptions::<String> {
            all,
            ..Default::default()
        }))
        .await
        .map_err(|e| format_docker_error("list Docker containers", e))?;

    let items: Vec<Value> = containers
        .into_iter()
        .map(|c| {
            let short_id = c
                .id
                .as_deref()
                .map(|s| s.chars().take(12).collect::<String>())
                .unwrap_or_default();
            let ports: Vec<String> = c
                .ports
                .unwrap_or_default()
                .into_iter()
                .map(|p| match (p.public_port, p.private_port, p.typ) {
                    (Some(pub_p), priv_p, Some(t)) => format!("{pub_p}->{priv_p}/{t:?}"),
                    (None, priv_p, Some(t)) => format!("{priv_p}/{t:?}"),
                    _ => format!("{}", p.private_port),
                })
                .collect();
            json!({
                "id": short_id,
                "names": c.names.unwrap_or_default(),
                "image": c.image.unwrap_or_default(),
                "state": c.state.unwrap_or_default(),
                "status": c.status.unwrap_or_default(),
                "ports": ports,
            })
        })
        .collect();

    Ok(serde_json::to_string_pretty(&items)?)
}

/// Fetch tail logs for a Docker container.
pub async fn exec_ops_docker_logs(args: &Value) -> Result<String> {
    let container = args
        .get("container")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .context("Missing required parameter 'container'")?;
    let tail = args
        .get("tail")
        .and_then(|v| v.as_u64())
        .unwrap_or(100)
        .min(1000)
        .to_string();
    let timestamps = args
        .get("timestamps")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let docker = connect_docker()?;
    let mut stream = docker.logs(
        container,
        Some(LogsOptions::<String> {
            stdout: true,
            stderr: true,
            timestamps,
            tail,
            ..Default::default()
        }),
    );

    let mut out = String::new();
    while let Some(chunk) = stream.next().await {
        let log = chunk.map_err(|e| format_docker_error(&format!("read logs for '{}'", container), e))?;
        out.push_str(&log.to_string());
    }
    Ok(out)
}

/// Perform a lifecycle action (start, stop, restart, remove) on a Docker container.
pub async fn exec_ops_docker_action(args: &Value) -> Result<String> {
    let container = args
        .get("container")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .context("Missing required parameter 'container'")?;
    let action = args
        .get("action")
        .and_then(|v| v.as_str())
        .context("Missing required parameter 'action'")?;

    let docker = connect_docker()?;
    match action {
        "start" => {
            docker
                .start_container(container, None::<StartContainerOptions<String>>)
                .await
                .map_err(|e| format_docker_error(&format!("start container '{}'", container), e))?;
        }
        "stop" => {
            docker
                .stop_container(container, Some(StopContainerOptions { t: 10 }))
                .await
                .map_err(|e| format_docker_error(&format!("stop container '{}'", container), e))?;
        }
        "restart" => {
            docker
                .restart_container(container, Some(RestartContainerOptions { t: 10 }))
                .await
                .map_err(|e| format_docker_error(&format!("restart container '{}'", container), e))?;
        }
        "remove" => {
            let force = args.get("force").and_then(|v| v.as_bool()).unwrap_or(false);
            docker
                .remove_container(
                    container,
                    Some(RemoveContainerOptions {
                        force,
                        ..Default::default()
                    }),
                )
                .await
                .map_err(|e| format_docker_error(&format!("remove container '{}'", container), e))?;
        }
        other => bail!(
            "Unsupported docker action '{}'. Allowed: start, stop, restart, remove",
            other
        ),
    }

    Ok(serde_json::to_string_pretty(&json!({
        "container": container,
        "action": action,
        "status": "ok"
    }))?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sys_info_returns_expected_fields() {
        let info = collect_sys_info(3);
        assert!(info.get("hostname").is_some());
        assert!(info["cpu"]["cores"].as_u64().unwrap_or(0) >= 1);
        assert!(info["memory"]["total_mb"].as_u64().unwrap_or(0) > 0);
    }
}
