//! Memory: what the container holds, what the browser holds of it,
//! and what each tab does.
//!
//! An agent has no other way to know whether another tab would fit,
//! or which tab to close for it. So the tool says.
//!
//! The rules:
//!
//! 1. **The container's memory is the kernel's count of it**: what it
//!    holds now, the most it has held, and the most it may hold, which
//!    is what the image's `memory` and its template's `extra_memory`
//!    come to. What is free is the difference.
//! 2. **The browser's memory is its processes' together**, each
//!    counted by its share of what it holds with the others, so that
//!    nothing is counted twice.
//! 3. **A tab's memory is its own process's.** Each tab is a site of
//!    its own, so the browser gives it a process of its own, which is
//!    the one that appeared when the tab was opened, and is no part of
//!    the browser's own face. A tab whose process could not be told
//!    apart then has no memory stated.
//! 4. **What cannot be read is absent**, and never guessed: outside a
//!    container, there is no count of one.

use serde_json::{Value, json};

use crate::browser::Control;

/// The container's memory, in bytes: rule 1.
pub async fn container() -> Value {
    let read = |name: &'static str| async move { tokio::fs::read_to_string(format!("/sys/fs/cgroup/{name}")).await.ok().and_then(|text| text.trim().parse::<u64>().ok()) };
    let (used, most_used, limit) = (read("memory.current").await, read("memory.peak").await, read("memory.max").await);
    let free = match (used, limit) {
        (Some(used), Some(limit)) => Some(limit.saturating_sub(used)),
        _ => None,
    };
    json!({ "used": used, "most_used": most_used, "limit": limit, "free": free })
}

/// The browser's processes, each by its id and what kind it is: rule
/// 2.
pub async fn processes(control: &Control) -> Vec<(u32, String)> {
    let Ok(said) = control.told(None, "SystemInfo.getProcessInfo", json!({})).await else { return Vec::new() };
    said["processInfo"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|process| Some((u32::try_from(process.get("id")?.as_u64()?).ok()?, process.get("type")?.as_str()?.to_string())))
        .collect()
}

/// The processes that show pages: what a tab's own process is one of.
/// Rule 3.
pub async fn renderers(control: &Control) -> Vec<u32> {
    processes(control).await.into_iter().filter(|(_, kind)| kind == "renderer").map(|(id, _)| id).collect()
}

/// Whether a process that shows pages shows a page of a tab's, and not
/// a part of the browser's own face, which the browser also makes one
/// of for each tab: rule 3. One that cannot be read is taken to.
pub async fn shows_a_page(process: u32) -> bool {
    match tokio::fs::read(format!("/proc/{process}/cmdline")).await {
        Ok(started_with) => {
            let started_with = String::from_utf8_lossy(&started_with);
            !started_with.contains("--top-chrome-webui") && !started_with.contains("--extension-process")
        }
        Err(_) => true,
    }
}

/// What `rollup`, a process's `smaps_rollup`, says it holds, in
/// bytes: its proportional share. Rule 2.
fn share(rollup: &str) -> Option<u64> {
    let line = rollup.lines().find(|line| line.starts_with("Pss:"))?;
    let kilobytes: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
    Some(kilobytes * 1024)
}

/// What one process holds, in bytes: rules 2 and 4.
pub async fn held(process: u32) -> Option<u64> {
    share(&tokio::fs::read_to_string(format!("/proc/{process}/smaps_rollup")).await.ok()?)
}

/// What the browser holds in all, in bytes, and how many processes it
/// is: rule 2. No count where none of them could be read.
pub async fn browser(control: &Control) -> (Option<u64>, usize) {
    let processes = processes(control).await;
    let mut total = None;
    for (process, _) in &processes {
        if let Some(held) = held(*process).await {
            total = Some(total.unwrap_or(0) + held);
        }
    }
    (total, processes.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_process_holds_its_share() {
        let rollup = "55d0c8e00000-7ffd4a1f2000 ---p 00000000 00:00 0                          [rollup]\nRss:              184320 kB\nPss:              101376 kB\nPss_Dirty:         90000 kB\nShared_Clean:      80000 kB\n";
        assert_eq!(share(rollup), Some(101_376 * 1024));
        assert_eq!((share("Rss: 5 kB\n"), share("")), (None, None));
    }

    #[tokio::test]
    async fn what_cannot_be_read_is_absent() {
        // Rule 4: this test runs in no container of the tool's, and of no process of its own.
        let container = container().await;
        assert!(container.get("free").is_some() && container.get("limit").is_some());
        assert_eq!(held(u32::MAX).await, None);
    }
}
