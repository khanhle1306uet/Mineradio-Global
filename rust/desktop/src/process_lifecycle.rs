//! OS-level child process lifecycle guarantees and complete descendant termination on app exit.

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

#[cfg(not(windows))]
use sysinfo::Pid;
use sysinfo::System;

#[cfg(windows)]
static KILL_ON_CLOSE_JOB: OnceLock<isize> = OnceLock::new();

/// Installs an OS-level kill-on-close Job Object on the current desktop process (Windows).
///
/// Any child process spawned directly or indirectly by `Mineradio.exe` (`msedgewebview2.exe`,
/// `ffmpeg.exe`, external wallpaper processes) inherits membership in this job and is
/// automatically reaped by the Windows kernel if `Mineradio.exe` exits, crashes, or is killed.
pub fn install_kill_on_close_job() {
    #[cfg(windows)]
    {
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
            SetInformationJobObject,
        };
        use windows::Win32::System::Threading::GetCurrentProcess;
        use windows::core::PCWSTR;

        if KILL_ON_CLOSE_JOB.get().is_some() {
            return;
        }

        // SAFETY: Standard Win32 Job Object creation and configuration for the current process.
        unsafe {
            let Ok(job) = CreateJobObjectW(None, PCWSTR::null()) else {
                return;
            };
            if job.is_invalid() {
                return;
            }
            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let set_ok = SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                (&mut info as *mut JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
            .is_ok();
            let assign_ok = if set_ok {
                AssignProcessToJobObject(job, GetCurrentProcess()).is_ok()
            } else {
                false
            };
            if assign_ok {
                // Intentionally keep handle open for process lifetime; kernel closes on exit.
                let _ = KILL_ON_CLOSE_JOB.set(job.0 as isize);
            } else {
                let _ = CloseHandle(job);
            }
        }
    }
}

/// Forcefully terminates all descendant processes of the current Mineradio desktop process
/// (including `msedgewebview2.exe`, active `ffmpeg` transcoders, and any helper children).
pub fn terminate_all_descendant_processes() -> usize {
    let mut terminated = mineradio_app::hls::kill_all_active_ffmpeg();

    let mut sys = System::new();
    sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
    let root_pid_u32 = std::process::id();

    let mut children_by_parent: HashMap<u32, Vec<u32>> = HashMap::new();
    for (pid, proc_info) in sys.processes() {
        if let Some(parent) = proc_info.parent() {
            children_by_parent
                .entry(parent.as_u32())
                .or_default()
                .push(pid.as_u32());
        }
    }

    // BFS order then reverse so deepest leaf children (e.g., renderers/ffmpeg) are killed before parents.
    let mut order = Vec::new();
    let mut visited = HashSet::new();
    visited.insert(root_pid_u32);
    let mut queue = std::collections::VecDeque::new();
    if let Some(root_kids) = children_by_parent.get(&root_pid_u32) {
        for &kid in root_kids {
            if visited.insert(kid) {
                queue.push_back(kid);
            }
        }
    }
    while let Some(pid_u32) = queue.pop_front() {
        order.push(pid_u32);
        if let Some(kids) = children_by_parent.get(&pid_u32) {
            for &kid in kids {
                if visited.insert(kid) {
                    queue.push_back(kid);
                }
            }
        }
    }
    order.reverse();

    for pid_u32 in order {
        #[cfg(windows)]
        {
            use windows::Win32::Foundation::CloseHandle;
            use windows::Win32::System::Threading::{OpenProcess, PROCESS_TERMINATE, TerminateProcess};

            // SAFETY: Terminating only direct/indirect child PIDs belonging to this app instance.
            unsafe {
                if let Ok(handle) = OpenProcess(PROCESS_TERMINATE, false, pid_u32) {
                    if TerminateProcess(handle, 0).is_ok() {
                        terminated += 1;
                    }
                    let _ = CloseHandle(handle);
                }
            }
        }
        #[cfg(not(windows))]
        {
            if let Some(proc_info) = sys.process(Pid::from_u32(pid_u32)) {
                if proc_info.kill() {
                    terminated += 1;
                }
            } else {
                let _ = Pid::from_u32(pid_u32);
            }
        }
    }

    terminated
}
