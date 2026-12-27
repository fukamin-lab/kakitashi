// SPDX-License-Identifier: Apache-2.0
use std::{
    io,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    sync::Mutex,
};

// Never hold this lock across process creation, blocking pipe I/O or wait.
// Cancellation can race creation, including before the child is installed.
#[derive(Default)]
pub(super) struct Slot(Mutex<(bool, Option<Child>)>);
impl Slot {
    pub fn cancel(&self) {
        let mut state = self.0.lock().unwrap();
        state.0 = true;
        if let Some(mut child) = state.1.take() {
            let _ = child.kill();
        }
    }
    pub fn exchange<T>(
        &self,
        arg: &str,
        send: impl FnOnce(&mut ChildStdin) -> io::Result<()>,
        read: impl FnOnce(&mut io::BufReader<ChildStdout>) -> io::Result<T>,
    ) -> io::Result<T> {
        let exe = std::env::current_exe()?;
        // The release test harness lives in release/deps, beside the real binary.
        #[cfg(test)]
        let exe = exe
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("kakitashi.exe");
        self.exchange_with(&exe, Some(arg), false, send, read)
    }
    pub(super) fn exchange_with<T>(
        &self,
        exe: &std::path::Path,
        arg: Option<&str>,
        keep: bool,
        send: impl FnOnce(&mut ChildStdin) -> io::Result<()>,
        read: impl FnOnce(&mut io::BufReader<ChildStdout>) -> io::Result<T>,
    ) -> io::Result<T> {
        if self.0.lock().unwrap().0 {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let mut command = Command::new(exe);
        command.args(arg);
        if keep {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000); // CREATE_NO_WINDOW
            for (key, _) in std::env::vars_os() {
                if key
                    .to_string_lossy()
                    .to_ascii_uppercase()
                    .starts_with("RTEN_")
                {
                    command.env_remove(key);
                }
            }
        }
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let mut input = child.stdin.take().unwrap();
        let output = child.stdout.take().unwrap();
        {
            let mut state = self.0.lock().unwrap();
            if state.0 {
                let _ = child.kill();
                return Err(io::ErrorKind::Interrupted.into());
            }
            state.1 = Some(child);
        }
        send(&mut input)?;
        let _parent_lifetime = keep.then_some(input);
        let result = read(&mut io::BufReader::new(output))?;
        // A complete reply is the last thing the child writes. Let it exit
        // normally. Keep cancellation available until the last byte arrived.
        let child = self.0.lock().unwrap().1.take();
        if keep && let Some(mut child) = child {
            // No process may remain holding the input pipe after the final reply.
            drop(_parent_lifetime);
            let _ = child.kill();
            let _ = child.wait();
        }
        Ok(result)
    }
}
