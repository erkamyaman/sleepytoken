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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TickAction {
    Continue,
    Stop,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Ok,
    Limit(Option<DateTime<Local>>),
    Reserved,
    Failed(String),
    Timeout(DateTime<Local>),
}

pub fn invoke(
    agent: &Agent,
    matcher: &Matcher,
    prompt: &str,
    cwd: &Path,
    log: &Path,
    deadline: DateTime<Local>,
    tick: &mut dyn FnMut() -> TickAction,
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
    // Windows has no process groups: a Job Object holds the agent and everything it starts, so `stop` can end them
    // all, and they die with the job if this process does. The agent starts suspended and runs only once it is in
    // the job, so nothing it starts can slip out.
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(job::CREATE_SUSPENDED);
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return Outcome::Failed(format!("could not start {bin}: {e}")),
    };
    #[cfg(windows)]
    let job = job::Job::holding(&child);
    #[cfg(windows)]
    if !job::resume(&child) {
        let _ = child.kill();
        let _ = child.wait();
        return Outcome::Failed(format!("could not start {bin}: it would not resume"));
    }
    let mut last_tick = std::time::Instant::now();
    let mut reserved = false;
    let mut timed_out_at = None;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if Local::now() < deadline && !stopped() => {
                std::thread::sleep(Duration::from_millis(500));
                if last_tick.elapsed() >= Duration::from_secs(30) {
                    last_tick = std::time::Instant::now();
                    if tick() == TickAction::Stop {
                        reserved = true;
                        #[cfg(windows)]
                        stop(&mut child, job.as_ref());
                        #[cfg(not(windows))]
                        stop(&mut child);
                        break None;
                    }
                }
            }
            _ => {
                timed_out_at = Some(Local::now());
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
        return if reserved {
            Outcome::Reserved
        } else {
            Outcome::Timeout(timed_out_at.unwrap_or_else(Local::now))
        };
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
        let how = match status.code() {
            Some(code) => format!("exit {code}"),
            None => signal_of(&status)
                .map_or_else(|| "exit -1".into(), |s| format!("killed by signal {s}")),
        };
        Outcome::Failed(if last.is_empty() {
            how
        } else {
            format!("{how}: {}", util::cut(last, 120))
        })
    }
}

/// The signal that ended the process, where the platform reports one.
fn signal_of(status: &std::process::ExitStatus) -> Option<i32> {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        status.signal()
    }
    #[cfg(not(unix))]
    {
        let _ = status;
        None
    }
}

#[cfg(windows)]
mod job {
    use std::os::windows::io::AsRawHandle;
    use std::process::Child;

    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
    };
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject, TerminateJobObject,
    };
    pub use windows_sys::Win32::System::Threading::CREATE_SUSPENDED;
    use windows_sys::Win32::System::Threading::{OpenThread, ResumeThread, THREAD_SUSPEND_RESUME};

    /// Let a child created with CREATE_SUSPENDED run. std keeps no thread handle, so find its threads.
    pub fn resume(child: &Child) -> bool {
        // SAFETY: the snapshot and thread handles are opened and closed here; the entry is zeroed with its size set.
        unsafe {
            let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
            if snapshot == INVALID_HANDLE_VALUE {
                return false;
            }
            let mut entry: THREADENTRY32 = std::mem::zeroed();
            entry.dwSize = size_of::<THREADENTRY32>() as u32;
            let mut resumed = false;
            let mut more = Thread32First(snapshot, &mut entry);
            while more != 0 {
                if entry.th32OwnerProcessID == child.id() {
                    let thread = OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID);
                    if !thread.is_null() {
                        resumed |= ResumeThread(thread) != u32::MAX;
                        CloseHandle(thread);
                    }
                }
                more = Thread32Next(snapshot, &mut entry);
            }
            CloseHandle(snapshot);
            resumed
        }
    }

    pub struct Job(HANDLE);

    impl Job {
        /// A job that holds `child` and every process it starts. None when Windows refuses; the caller then
        /// falls back to ending the direct child only.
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

#[cfg(all(test, unix))]
mod unix_tests {
    use super::*;
    use crate::agents::UsageKind;

    fn run(script: &str) -> Outcome {
        let tmp = tempfile::tempdir().unwrap();
        let agent = Agent {
            name: "sh".into(),
            command: ["sh", "-c", script, "{prompt}"].map(String::from).to_vec(),
            limit_patterns: vec![],
            sessions: vec![],
            usage: UsageKind::None,
            path: None,
            reserve_percent: None,
            daily_requests: None,
        };
        invoke(
            &agent,
            &Matcher::new(&[]),
            "task",
            tmp.path(),
            &tmp.path().join("log.txt"),
            Local::now() + chrono::Duration::seconds(60),
            &mut || TickAction::Continue,
        )
    }

    #[test]
    fn a_failed_agent_with_no_output_reports_only_its_exit_code() {
        assert_eq!(run("exit 3"), Outcome::Failed("exit 3".into()));
    }

    #[test]
    fn an_agent_killed_by_a_signal_reports_the_signal() {
        assert_eq!(
            run("kill -KILL $$"),
            Outcome::Failed("killed by signal 9".into())
        );
    }

    #[test]
    fn the_last_output_line_follows_the_reason() {
        assert_eq!(
            run("echo boom >&2; exit 3"),
            Outcome::Failed("exit 3: boom".into())
        );
        assert_eq!(
            run("echo oom; kill -KILL $$"),
            Outcome::Failed("killed by signal 9: oom".into())
        );
    }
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

    fn powershell_agent() -> Agent {
        Agent {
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
            reserve_percent: None,
            daily_requests: None,
        }
    }

    // The agent starts suspended so it can be put in the job first; it must still run to the end afterwards.
    #[test]
    fn an_agent_that_finishes_on_its_own_still_succeeds() {
        let tmp = tempfile::tempdir().unwrap();
        let outcome = invoke(
            &powershell_agent(),
            &Matcher::new(&[]),
            "Set-Content -Path done.txt -Value ok",
            tmp.path(),
            &tmp.path().join("log.txt"),
            Local::now() + chrono::Duration::seconds(60),
            &mut || TickAction::Continue,
        );
        assert_eq!(outcome, Outcome::Ok);
        assert!(tmp.path().join("done.txt").exists());
    }

    // The agent is a PowerShell that starts `ping` (the tool the agent started) and then waits. When the deadline
    // passes, the agent and the tool must both be gone: killing only the direct child leaves `ping` running.
    #[test]
    fn deadline_stops_the_whole_process_tree() {
        let tmp = tempfile::tempdir().unwrap();
        let agent = powershell_agent();
        let script = "$p = Start-Process -PassThru -WindowStyle Hidden -FilePath ping \
                      -ArgumentList '-n','120','127.0.0.1'; \
                      Set-Content -Path tool.pid -Value $p.Id; Start-Sleep -Seconds 120";
        // Generous: PowerShell can take well over 8 s to start on a loaded CI runner, and the
        // tool must be running before the deadline passes.
        let deadline = Local::now() + chrono::Duration::seconds(25);
        let outcome = invoke(
            &agent,
            &Matcher::new(&[]),
            script,
            tmp.path(),
            &tmp.path().join("log.txt"),
            deadline,
            &mut || TickAction::Continue,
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
        assert!(matches!(outcome, Outcome::Timeout(_)), "{outcome:?}");
        assert!(
            gone,
            "the tool the agent started (pid {pid}) is still running"
        );
    }

    // npm installs an agent as `<name>.cmd` plus an extensionless shell script. Neither can take a
    // multi-line prompt: Windows cannot start the script, and Rust refuses line breaks in arguments
    // to a batch file. The agent must still get the whole prompt.
    #[test]
    fn an_npm_installed_agent_gets_a_multi_line_prompt() {
        if crate::util::which("node").is_none() {
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let bin = tmp.path().join("npm");
        let script = bin.join("node_modules").join("fake-agent").join("cli.js");
        std::fs::create_dir_all(script.parent().unwrap()).unwrap();
        std::fs::write(
            &script,
            "require('fs').writeFileSync('prompt.txt', process.argv[2])\n",
        )
        .unwrap();
        std::fs::write(bin.join("fake-agent"), "#!/bin/sh\n").unwrap();
        std::fs::write(
            bin.join("fake-agent.cmd"),
            crate::util::npm_shim(r"node_modules\fake-agent\cli.js"),
        )
        .unwrap();
        let work = tmp.path().join("work");
        std::fs::create_dir_all(&work).unwrap();
        let mut agent = powershell_agent();
        agent.command = vec!["fake-agent".into(), "{prompt}".into()];
        agent.path = Some(bin.join("fake-agent.cmd"));
        let prompt = "Read TASK.md.\nNever push.";
        let outcome = invoke(
            &agent,
            &Matcher::new(&[]),
            prompt,
            &work,
            &tmp.path().join("log.txt"),
            Local::now() + chrono::Duration::seconds(60),
            &mut || TickAction::Continue,
        );
        assert_eq!(outcome, Outcome::Ok);
        assert_eq!(
            std::fs::read_to_string(work.join("prompt.txt")).unwrap(),
            prompt
        );
    }
}
