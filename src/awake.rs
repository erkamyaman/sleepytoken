//! Keeps the machine from sleeping while a night runs: `caffeinate` on macOS, `systemd-inhibit` on Linux and
//! `SetThreadExecutionState` on Windows. Everything is let go when the `Awake` value is dropped (the night ended or
//! Ctrl-C) and, for the helper programs, when this process disappears.

use std::process::{Child, Command, Stdio};

use crate::util;

pub struct Awake {
    helper: Option<Child>,
    // kept for its Drop, which gives the requirement back
    #[cfg(windows)]
    _hold: Option<windows::Hold>,
}

impl Awake {
    /// Asks the system not to sleep. When the platform has no way to (or the tool is missing) it quietly does nothing.
    pub fn new() -> Awake {
        let pid = std::process::id();
        let helper = helper_command(pid).and_then(|mut cmd| {
            cmd.stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .ok()
        });
        Awake {
            helper,
            #[cfg(windows)]
            _hold: windows::Hold::new(),
        }
    }

    /// True when the system was told to stay awake.
    #[cfg(all(test, windows))]
    fn holding(&self) -> bool {
        self._hold.is_some()
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        if let Some(mut child) = self.helper.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn helper_command(pid: u32) -> Option<Command> {
    if cfg!(target_os = "macos") && util::which("caffeinate").is_some() {
        let mut cmd = Command::new("caffeinate");
        cmd.args(["-i", "-w", &pid.to_string()]);
        return Some(cmd);
    }
    if cfg!(target_os = "linux") && util::which("systemd-inhibit").is_some() {
        return Some(inhibit_command(pid));
    }
    None
}

/// `systemd-inhibit` holds its lock for as long as the command it runs; that command waits for `pid` to exit.
#[cfg(any(target_os = "linux", test))]
fn inhibit_command(pid: u32) -> Command {
    let mut cmd = Command::new("systemd-inhibit");
    cmd.args([
        "--what=idle:sleep",
        "--who=sleepytoken",
        "--why=running tonight's tasks",
        "--mode=block",
        "sh",
        "-c",
        r#"while kill -0 "$1" 2>/dev/null; do sleep 5; done"#,
        "sh",
        &pid.to_string(),
    ]);
    cmd
}

#[cfg(not(any(target_os = "linux", test)))]
fn inhibit_command(_pid: u32) -> Command {
    unreachable!("only used on Linux")
}

#[cfg(windows)]
mod windows {
    use std::sync::mpsc::{self, Sender};
    use std::thread::JoinHandle;

    use windows_sys::Win32::System::Power::{
        ES_CONTINUOUS, ES_SYSTEM_REQUIRED, SetThreadExecutionState,
    };

    const KEEP: u32 = ES_CONTINUOUS | ES_SYSTEM_REQUIRED;

    /// The requirement belongs to the thread that made it, so a thread of its own holds it until told to stop.
    pub struct Hold {
        stop: Option<Sender<()>>,
        thread: Option<JoinHandle<()>>,
        #[cfg(test)]
        pub seen: u32,
    }

    impl Hold {
        pub fn new() -> Option<Hold> {
            let (stop, stopped) = mpsc::channel::<()>();
            let (seen_tx, seen_rx) = mpsc::channel::<u32>();
            let thread = std::thread::spawn(move || {
                // SAFETY: SetThreadExecutionState takes only flags and changes only this thread's own state.
                unsafe {
                    if SetThreadExecutionState(KEEP) == 0 {
                        let _ = seen_tx.send(0);
                        return;
                    }
                    // Asking again with the same flags returns the state that is held right now.
                    let _ = seen_tx.send(SetThreadExecutionState(KEEP));
                    let _ = stopped.recv(); // returns when the sender is dropped
                    SetThreadExecutionState(ES_CONTINUOUS);
                }
            });
            let seen = seen_rx.recv().unwrap_or(0);
            let mut hold = Hold {
                stop: Some(stop),
                thread: Some(thread),
                #[cfg(test)]
                seen,
            };
            if seen & ES_SYSTEM_REQUIRED == 0 {
                hold.release();
                return None;
            }
            Some(hold)
        }

        fn release(&mut self) {
            drop(self.stop.take());
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
        }
    }

    impl Drop for Hold {
        fn drop(&mut self) {
            self.release();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linux_inhibit_holds_idle_and_sleep_until_the_process_is_gone() {
        let cmd = inhibit_command(4242);
        assert_eq!(cmd.get_program(), "systemd-inhibit");
        let args: Vec<String> = cmd
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert_eq!(args[0], "--what=idle:sleep");
        assert!(args.contains(&"--who=sleepytoken".to_string()));
        assert!(args.contains(&"--mode=block".to_string()));
        // the held command is a loop that watches the pid we pass last
        let script = args
            .iter()
            .position(|a| a == "-c")
            .map(|i| &args[i + 1])
            .unwrap();
        assert!(script.contains(r#"kill -0 "$1""#));
        assert_eq!(args.last().unwrap(), "4242");
    }

    #[cfg(windows)]
    #[test]
    fn windows_holds_the_system_awake_and_lets_go_when_dropped() {
        use windows_sys::Win32::System::Power::{ES_CONTINUOUS, ES_SYSTEM_REQUIRED};
        let awake = Awake::new();
        assert!(awake.holding(), "SetThreadExecutionState was refused");
        let hold = awake._hold.as_ref().unwrap();
        assert_ne!(
            hold.seen & ES_SYSTEM_REQUIRED,
            0,
            "ES_SYSTEM_REQUIRED is held"
        );
        assert_ne!(
            hold.seen & ES_CONTINUOUS,
            0,
            "and stays held until released"
        );
        // dropping ends the holding thread, which gives the requirement back
        drop(awake);
    }
}
