//! A program in a terminal nobody sees, for the one command of Claude Code's
//! that will not run without one (`claude mcp login`: "this isn't an
//! interactive terminal"). What it shows is passed on as plain text; what it
//! asks of a terminal is answered. The ways of the two systems are the ones
//! `accounts::capture` learned: Windows' pseudo-console waits for the cursor's
//! place before it shows anything, and stays open after its program ended.

use crate::claude::accounts::capture::RunSpec;

/// Wide enough that no address is broken over two lines.
#[cfg(feature = "token-capture")]
const COLS: u16 = 6000;
#[cfg(feature = "token-capture")]
const ROWS: u16 = 50;

#[cfg(feature = "token-capture")]
pub use pty::Terminal;

#[cfg(feature = "token-capture")]
mod pty {
    use std::io::{Read as _, Write as _};
    use std::sync::{Arc, Mutex, MutexGuard};
    use std::time::Duration;

    use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};

    use super::{RunSpec, COLS, ROWS};
    use crate::claude::accounts::capture::{Stripper, CURSOR_REPORT};

    /// How often the program is looked at, and how long the terminal stays
    /// open after it, for its last words.
    const LOOK: Duration = Duration::from_millis(100);
    const LAST_WORDS: Duration = Duration::from_millis(250);

    /// The program that runs in it.
    pub struct Terminal {
        child: Mutex<Option<Box<dyn Child + Send + Sync>>>,
        master: Mutex<Option<Box<dyn MasterPty + Send>>>,
    }

    impl std::fmt::Debug for Terminal {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("Terminal")
        }
    }

    fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
        m.lock().unwrap_or_else(|p| p.into_inner())
    }

    impl Terminal {
        /// Start it. `shown` gets what it shows as it comes, `ended` its exit
        /// code (none: it was stopped), once, after the last of that.
        pub fn start(
            spec: &RunSpec,
            mut shown: impl FnMut(&str) + Send + 'static,
            ended: impl FnOnce(Option<u32>) + Send + 'static,
        ) -> Result<Arc<Self>, String> {
            let size = PtySize {
                rows: ROWS,
                cols: COLS,
                pixel_width: 0,
                pixel_height: 0,
            };
            let pair = native_pty_system()
                .openpty(size)
                .map_err(|e| e.to_string())?;
            let mut cmd = CommandBuilder::new(&spec.program);
            cmd.args(&spec.args);
            if let Some(cwd) = &spec.cwd {
                cmd.cwd(cwd);
            }
            for (key, value) in &spec.env {
                match value {
                    Some(v) => cmd.env(key, v),
                    None => cmd.env_remove(key),
                }
            }
            let child = pair.slave.spawn_command(cmd).map_err(|e| e.to_string())?;
            drop(pair.slave);
            let mut from = pair.master.try_clone_reader().map_err(|e| e.to_string())?;
            let mut to = pair.master.take_writer().map_err(|e| e.to_string())?;
            let terminal = Arc::new(Self {
                child: Mutex::new(Some(child)),
                master: Mutex::new(Some(pair.master)),
            });

            let (said, exit) = std::sync::mpsc::channel();
            let watched = terminal.clone();
            std::thread::Builder::new()
                .name("terminal-exit".into())
                .spawn(move || {
                    let _ = said.send(watched.wait());
                    std::thread::sleep(LAST_WORDS);
                    lock(&watched.master).take();
                })
                .map_err(|e| e.to_string())?;
            std::thread::Builder::new()
                .name("terminal".into())
                .spawn(move || {
                    let (mut plain, mut buf) = (Stripper::default(), [0u8; 8192]);
                    while let Ok(n @ 1..) = from.read(&mut buf) {
                        let text = plain.feed(&buf[..n]);
                        for _ in 0..std::mem::take(&mut plain.cursor_queries) {
                            let _ = to.write_all(CURSOR_REPORT).and_then(|_| to.flush());
                        }
                        shown(&text);
                    }
                    ended(exit.recv().ok().flatten());
                })
                .map_err(|e| e.to_string())?;
            Ok(terminal)
        }

        /// Its exit code once it ended; none when it was stopped.
        fn wait(&self) -> Option<u32> {
            loop {
                let ended = lock(&self.child).as_mut()?.try_wait();
                match ended {
                    Ok(None) => std::thread::sleep(LOOK),
                    Ok(Some(status)) => {
                        lock(&self.child).take();
                        return Some(status.exit_code());
                    }
                    Err(_) => return None,
                }
            }
        }

        /// End it. It leaves here at once: nothing signals its number again,
        /// which may be another program's by then.
        pub fn stop(&self) {
            if let Some(mut child) = lock(&self.child).take() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }
}

/// Without terminals in this build nothing starts in one.
#[cfg(not(feature = "token-capture"))]
#[derive(Debug)]
pub struct Terminal;

#[cfg(not(feature = "token-capture"))]
impl Terminal {
    pub fn start(
        _spec: &RunSpec,
        _shown: impl FnMut(&str) + Send + 'static,
        _ended: impl FnOnce(Option<u32>) + Send + 'static,
    ) -> Result<std::sync::Arc<Self>, String> {
        Err(
            "This build of Mother Claude cannot run it. Run `claude mcp login` in a terminal."
                .into(),
        )
    }

    pub fn stop(&self) {}
}
