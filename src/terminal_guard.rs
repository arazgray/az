//! On Unix a small watchdog keeps a copy of the original terminal settings.
//! Its pipe closes even when the editor cannot run cleanup (e.g. SIGTERM).
use std::{io::Write, process::Child};

pub(crate) const LEAVE_SCREEN: &str =
    "\x1b[?1002l\x1b[?1006l\x1b[?1000l\x1b[?2004l\x1b[0m\x1b[?25h\x1b[?1049l\r\n";

pub(crate) struct Watchdog(Child);

impl Watchdog {
    #[cfg(unix)]
    pub(crate) fn start(settings: &str) -> std::io::Result<Self> {
        use std::{
            fs::OpenOptions,
            io::{self, BufRead, BufReader},
            process::{Command, Stdio},
        };
        let mut command = Command::new("sh");
        command.args(["-c", r#"
            trap '' HUP INT TERM
            printf 'ready\n'
            if ! IFS= read -r restored; then
                stty "$1" <&2 || stty sane <&2
                printf '\033[?1002l\033[?1006l\033[?1000l\033[?2004l\033[0m\033[?25h\033[?1049l\r\n' >&2
            fi
        "#, "az-terminal-guard", settings]).stdin(Stdio::piped()).stdout(Stdio::piped());
        if let Ok(terminal) = OpenOptions::new().read(true).write(true).open("/dev/tty") {
            command.stderr(terminal);
        }
        let mut child = command.spawn()?;
        let mut ready = String::new();
        // Take stdout so the parent never waits to read through the child tty.
        let result = BufReader::new(child.stdout.take().unwrap()).read_line(&mut ready);
        if !matches!(result, Ok(_) if ready == "ready\n") {
            drop(child.stdin.take());
            let _ = child.wait();
            return Err(io::Error::other("terminal watchdog failed to start"));
        }
        Ok(Self(child))
    }

    pub(crate) fn finish(mut self, restored: bool) {
        if let Some(mut pipe) = self.0.stdin.take() {
            if restored {
                let _ = pipe.write_all(b"restored\n");
            }
        }
        let _ = self.0.wait();
    }
}
