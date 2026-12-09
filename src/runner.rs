use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use chrono::{DateTime, Local};

use crate::agents::Agent;
use crate::limits::{self, Matcher};
use crate::util;

static STOP: AtomicBool = AtomicBool::new(false);

pub fn request_stop() {
    STOP.store(true, Ordering::SeqCst);
}

pub fn stopped() -> bool {
    STOP.load(Ordering::SeqCst)
}

#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Ok,
    Limit(Option<DateTime<Local>>),
    Failed(String),
    Timeout,
}

pub fn invoke(
    agent: &Agent,
    matcher: &Matcher,
    prompt: &str,
    cwd: &Path,
    log: &Path,
    deadline: DateTime<Local>,
    tick: &mut dyn FnMut(),
) -> Outcome {
    let argv = agent.argv(prompt);
    let Some((bin, args)) = argv.split_first() else {
        return Outcome::Failed("empty command".into());
    };
    let start_len = std::fs::metadata(log).map(|m| m.len()).unwrap_or(0);
    let Ok(file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log)
    else {
        return Outcome::Failed(format!("cannot write {}", log.display()));
    };
    let Ok(err_file) = file.try_clone() else {
        return Outcome::Failed("cannot clone log handle".into());
    };
    let mut cmd = Command::new(bin);
    cmd.args(args)
        .current_dir(cwd)
        .env("SLEEPYTOKEN", "1")
        .env("CI", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::from(file))
        .stderr(Stdio::from(err_file));
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return Outcome::Failed(format!("could not start {bin}: {e}")),
    };
    // Windows has no process groups: a Job Object holds the agent and everything it starts, so `stop` can end them
    // all, and they die with the job if this process does.
    #[cfg(windows)]
    let job = job::Job::holding(&child);
    let mut last_tick = std::time::Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if Local::now() < deadline && !stopped() => {
                std::thread::sleep(Duration::from_millis(500));
                if last_tick.elapsed() >= Duration::from_secs(30) {
                    last_tick = std::time::Instant::now();
                    tick();
                }
            }
            _ => {
                #[cfg(windows)]
                stop(&mut child, job.as_ref());
                #[cfg(not(windows))]
                stop(&mut child);
                break None;
            }
        }
    };
    let end_len = std::fs::metadata(log).map(|m| m.len()).unwrap_or(start_len);
    let written = end_len.saturating_sub(start_len);
    let tail = util::read_tail(log, written.min(8192));
    let Some(status) = status else {
        return Outcome::Timeout;
    };
    let exit = if status.success() {
        limits::ExitStatus::Ok
    } else {
        limits::ExitStatus::Failed
    };
    if matcher.hit(&tail, exit, written) {
        return Outcome::Limit(limits::parse_reset(&tail, Local::now()));
    }
    if status.success() {
        Outcome::Ok
    } else {
        let last = tail
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("");
        Outcome::Failed(format!(
            "exit {}: {}",
            status.code().unwrap_or(-1),
            util::cut(last, 120)
        ))
    }
}

#[cfg(windows)]
mod job {
    use std::os::windows::io::AsRawHandle;
    use std::process::Child;

    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject, TerminateJobObject,
    };

    pub struct Job(HANDLE);

    impl Job {
        /// A job that holds `child` and every process it starts from now on. None when Windows refuses; the
        /// caller then falls back to ending the direct child only.
        pub fn holding(child: &Child) -> Option<Job> {
            // SAFETY: plain Win32 calls on handles owned here; the info struct is zeroed and then filled in.
            unsafe {
                let handle = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                if handle.is_null() {
                    return None;
                }
                let job = Job(handle);
                let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                let set = SetInformationJobObject(
                    handle,
                    JobObjectExtendedLimitInformation,
                    (&raw const info).cast(),
                    size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                );
                if set == 0 || AssignProcessToJobObject(handle, child.as_raw_handle()) == 0 {
                    return None;
                }
                Some(job)
            }
        }

        pub fn terminate(&self) {
            // SAFETY: the handle stays open until this value is dropped.
            unsafe {
                TerminateJobObject(self.0, 1);
            }
        }
    }

    impl Drop for Job {
        fn drop(&mut self) {
            // SAFETY: the handle was created in `holding` and is closed once.
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

#[cfg(windows)]
fn stop(child: &mut std::process::Child, job: Option<&job::Job>) {
    if let Some(job) = job {
        job.terminate();
    }
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(not(windows))]
fn stop(child: &mut std::process::Child) {
    #[cfg(unix)]
    {
        let group = format!("-{}", child.id());
        let _ = Command::new("kill").args(["-TERM", &group]).status();
        for _ in 0..20 {
            if matches!(child.try_wait(), Ok(Some(_))) {
                return;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        let _ = Command::new("kill").args(["-KILL", &group]).status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(all(test, windows))]
mod windows_tests {
    use super::*;
    use crate::agents::UsageKind;

    fn alive(pid: u32) -> bool {
        let out = Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"])
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).contains(&format!("\"{pid}\""))
    }

    fn wait_gone(pid: u32) -> bool {
        for _ in 0..40 {
            if !alive(pid) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        false
    }

    // The agent is a PowerShell that starts `ping` (the tool the agent started) and then waits. When the deadline
    // passes, the agent and the tool must both be gone: killing only the direct child leaves `ping` running.
    #[test]
    fn deadline_stops_the_whole_process_tree() {
        let tmp = tempfile::tempdir().unwrap();
        let agent = Agent {
            name: "tree".into(),
            command: [
                "powershell",
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "{prompt}",
            ]
            .map(String::from)
            .to_vec(),
            limit_patterns: vec![],
            sessions: vec![],
            usage: UsageKind::None,
            path: None,
        };
        let script = "$p = Start-Process -PassThru -WindowStyle Hidden -FilePath ping \
                      -ArgumentList '-n','120','127.0.0.1'; \
                      Set-Content -Path tool.pid -Value $p.Id; Start-Sleep -Seconds 120";
        let deadline = Local::now() + chrono::Duration::seconds(8);
        let outcome = invoke(
            &agent,
            &Matcher::new(&[]),
            script,
            tmp.path(),
            &tmp.path().join("log.txt"),
            deadline,
            &mut || {},
        );
        let pid: u32 = std::fs::read_to_string(tmp.path().join("tool.pid"))
            .expect("the agent started its tool before the deadline")
            .trim()
            .parse()
            .unwrap();
        let gone = wait_gone(pid);
        if !gone {
            let _ = Command::new("taskkill")
                .args(["/F", "/PID", &pid.to_string()])
                .status();
        }
        assert_eq!(outcome, Outcome::Timeout);
        assert!(
            gone,
            "the tool the agent started (pid {pid}) is still running"
        );
    }
}
