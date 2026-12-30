//! How a run runs here (docs/PLAN-MACHINES.md Phase 4, decision 3).
//!
//! * **The shell**: macOS `/bin/zsh -lc` (the login shell's `PATH`, on top
//!   of the one the app recovered for `claude` at start); Windows
//!   PowerShell 7 (`pwsh`) when it is installed, else Windows PowerShell,
//!   both `-NoLogo -NoProfile -NonInteractive -Command`, the command in a
//!   wrapper that reports a program's own exit code as the run's and draws
//!   no progress bar; elsewhere `bash -lc`, else `sh -c`. Never
//!   `-EncodedCommand`: with it PowerShell takes whoever reads its errors
//!   for another PowerShell, and writes every error, warning and progress
//!   bar as XML. `machine_list` names each computer's shell so Claude writes
//!   the command for it.
//! * **The environment**: Mother Claude's own, scrubbed as an owned
//!   session's child is (`control::SCRUBBED_ENV`, the account's tokens, API
//!   keys and provider switches, `MOTHER_CLAUDE_OWNED`), plus
//!   `MOTHER_CLAUDE_RUN=1` and `GIT_TERMINAL_PROMPT=0` (nothing may wait on
//!   a prompt nobody sees), and on Windows `PYTHONUTF8=1` unless the user set
//!   it. Its input is empty.
//! * **The tree**: the shell starts in a process group of its own (unix)
//!   or a job object (Windows; what was started outside of it is found by
//!   the list of processes), so a cancel or a timeout ends everything it
//!   started — and so does the end of the command, for whatever it left
//!   running in the background: a run leaves nothing behind that would hold
//!   its work folder's files (docs/MACHINES.md "How it runs" says what can).

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::io::AsyncReadExt;

#[cfg(windows)]
use crate::claude::takeover::{self, Process};
#[cfg(windows)]
use std::os::windows::io::{AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle};

/// How long a stopped tree gets to end before it is killed (unix).
#[cfg(unix)]
const GRACE: Duration = Duration::from_secs(3);
/// How long the output may take to drain once the command ended.
const DRAIN: Duration = Duration::from_secs(5);

/// The shells a run may use.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ShellKind {
    Zsh,
    Bash,
    Sh,
    /// PowerShell 7.
    Pwsh,
    /// Windows PowerShell 5.1.
    Powershell,
}

impl ShellKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ShellKind::Zsh => "zsh",
            ShellKind::Bash => "bash",
            ShellKind::Sh => "sh",
            ShellKind::Pwsh => "pwsh",
            ShellKind::Powershell => "powershell",
        }
    }

    /// The name people know it by.
    pub fn label(self) -> &'static str {
        match self {
            ShellKind::Zsh => "zsh",
            ShellKind::Bash => "bash",
            ShellKind::Sh => "sh",
            ShellKind::Pwsh => "PowerShell 7",
            ShellKind::Powershell => "Windows PowerShell",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "zsh" => Some(ShellKind::Zsh),
            "bash" => Some(ShellKind::Bash),
            "sh" => Some(ShellKind::Sh),
            "pwsh" => Some(ShellKind::Pwsh),
            "powershell" => Some(ShellKind::Powershell),
            _ => None,
        }
    }

    pub fn is_powershell(self) -> bool {
        matches!(self, ShellKind::Pwsh | ShellKind::Powershell)
    }
}

/// A shell: which, and its program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shell {
    pub kind: ShellKind,
    pub program: PathBuf,
}

impl Shell {
    /// This computer's (found once).
    pub fn here() -> &'static Shell {
        static HERE: OnceLock<Shell> = OnceLock::new();
        HERE.get_or_init(detect)
    }

    /// The arguments (after the program) that run `command`.
    pub fn args(&self, command: &str) -> Vec<OsString> {
        match self.kind {
            ShellKind::Zsh | ShellKind::Bash => vec!["-lc".into(), command.into()],
            ShellKind::Sh => vec!["-c".into(), command.into()],
            ShellKind::Pwsh | ShellKind::Powershell => {
                let mut args: Vec<OsString> = vec![
                    "-NoLogo".into(),
                    "-NoProfile".into(),
                    "-NonInteractive".into(),
                ];
                if self.kind == ShellKind::Powershell {
                    // Windows PowerShell runs no script unless somebody
                    // allowed it, and finds `npm.ps1` before `npm.cmd`: a
                    // plain `npm test` would fail. As PowerShell 7 has it.
                    args.extend(["-ExecutionPolicy".into(), "RemoteSigned".into()]);
                }
                args.push("-Command".into());
                args.push(powershell_script(command).into());
                args
            }
        }
    }
}

/// The script PowerShell runs for `command`: its output in UTF-8 and as a
/// log takes it (no progress bars, PowerShell 7's errors without colours),
/// and the exit code of the program it ran last (a cmdlet that failed: 1) as
/// its own — PowerShell would otherwise turn every native code into 0 or 1.
///
/// PowerShell reads a script whole before its first line runs, so `command` is
/// a text in it that it reads once the output is set: what it cannot read is
/// then quoted in the letters it was written in, and every error counts the
/// command's own lines. (One that `return`s says nothing of how it went: only a
/// program that failed counts then, or that it could not be read at all.)
pub fn powershell_script(command: &str) -> String {
    let command = quoted(&format!("{command}\n$mcRunOk = $?"));
    format!(
        "$ErrorActionPreference = 'Continue'\n\
         $ProgressPreference = 'SilentlyContinue'\n\
         if ($PSStyle) {{ $PSStyle.OutputRendering = 'PlainText' }}\n\
         try {{ [Console]::OutputEncoding = [System.Text.Encoding]::UTF8 }} catch {{}}\n\
         $OutputEncoding = [System.Text.Encoding]::UTF8\n\
         $global:LASTEXITCODE = 0\n\
         $mcRunOk = $null\n\
         Invoke-Expression {command}\n\
         $mcRunRead = $?\n\
         if ($null -ne $global:LASTEXITCODE -and $global:LASTEXITCODE -ne 0) {{ exit $global:LASTEXITCODE }}\n\
         if ($null -eq $mcRunOk) {{ $mcRunOk = $mcRunRead }}\n\
         if (-not $mcRunOk) {{ exit 1 }}\n\
         exit 0\n"
    )
}

/// `text` as PowerShell quotes it: each mark it takes for a single quote, the
/// curly ones too, stands twice.
fn quoted(text: &str) -> String {
    let marks = ['\'', '\u{2018}', '\u{2019}', '\u{201a}', '\u{201b}'];
    let mut out = String::with_capacity(text.len() + 16);
    out.push('\'');
    for c in text.chars() {
        out.push(c);
        if marks.contains(&c) {
            out.push(c);
        }
    }
    out.push('\'');
    out
}

#[cfg(not(target_os = "macos"))]
fn on_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .filter(|d| !d.as_os_str().is_empty())
        .map(|d| d.join(name))
        .find(|p| p.is_file())
}

#[cfg(windows)]
fn detect() -> Shell {
    let pwsh = on_path("pwsh.exe").or_else(|| {
        ["ProgramFiles", "ProgramW6432"]
            .iter()
            .filter_map(std::env::var_os)
            .map(|d| PathBuf::from(d).join(r"PowerShell\7\pwsh.exe"))
            .find(|p| p.is_file())
    });
    if let Some(program) = pwsh {
        return Shell {
            kind: ShellKind::Pwsh,
            program,
        };
    }
    let root = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let ps = root.join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    Shell {
        kind: ShellKind::Powershell,
        program: if ps.is_file() {
            ps
        } else {
            PathBuf::from("powershell.exe")
        },
    }
}

#[cfg(target_os = "macos")]
fn detect() -> Shell {
    let zsh = Path::new("/bin/zsh");
    if zsh.is_file() {
        return Shell {
            kind: ShellKind::Zsh,
            program: zsh.to_path_buf(),
        };
    }
    Shell {
        kind: ShellKind::Sh,
        program: PathBuf::from("/bin/sh"),
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
fn detect() -> Shell {
    match on_path("bash").or_else(|| Some(PathBuf::from("/bin/bash")).filter(|p| p.is_file())) {
        Some(program) => Shell {
            kind: ShellKind::Bash,
            program,
        },
        None => Shell {
            kind: ShellKind::Sh,
            program: PathBuf::from("/bin/sh"),
        },
    }
}

/// Git's variables that would point a build's git at another repository.
const GIT_ENV: [&str; 6] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_COMMON_DIR",
    "GIT_NAMESPACE",
];

/// The run's environment: scrubbed as an owned session's child is, plus
/// `MOTHER_CLAUDE_RUN=1`.
pub fn scrub(cmd: &mut tokio::process::Command) {
    for key in crate::claude::control::SCRUBBED_ENV {
        cmd.env_remove(key);
    }
    for key in crate::claude::accounts::ACCOUNT_OVERRIDE_ENV {
        cmd.env_remove(key);
    }
    for key in GIT_ENV {
        cmd.env_remove(key);
    }
    cmd.env_remove(crate::claude::control::OWNED_ENV);
    cmd.env_remove("MOTHER_CLAUDE_SESSION");
    cmd.env("MOTHER_CLAUDE_RUN", "1");
    cmd.env("GIT_TERMINAL_PROMPT", "0");
    // Where its output is read, Python on Windows writes in the system's old code
    // page, and stops with an error at a letter that has none.
    if cfg!(windows) && std::env::var_os(PYTHON_UTF8).is_none() {
        cmd.env(PYTHON_UTF8, "1");
    }
}

/// Python's own switch for UTF-8 everywhere, as it has it by itself from 3.15 on.
const PYTHON_UTF8: &str = "PYTHONUTF8";

// ─── the process tree ──────────────────────────────────────────────────────────

/// A job object holding a run's processes; closing it ends them.
#[cfg(windows)]
struct Job(windows_sys::Win32::Foundation::HANDLE);

// SAFETY: a job handle is a kernel handle, usable from any thread.
#[cfg(windows)]
unsafe impl Send for Job {}
// SAFETY: as above; the calls made through it are thread-safe.
#[cfg(windows)]
unsafe impl Sync for Job {}

#[cfg(windows)]
impl Job {
    /// A job that ends its processes when its last handle closes, holding
    /// `child` (and so everything `child` starts from now on).
    fn holding(child: &tokio::process::Child) -> Option<Job> {
        use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
        use windows_sys::Win32::System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
            SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        };
        let process = child.raw_handle()? as HANDLE;
        // SAFETY: plain Win32 calls; `info` lives across the call that
        // reads it, and the handles are closed on every failure.
        unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if job.is_null() {
                return None;
            }
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let set = SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                &info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION as *const core::ffi::c_void,
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            );
            if set == 0 || AssignProcessToJobObject(job, process) == 0 {
                CloseHandle(job);
                return None;
            }
            Some(Job(job))
        }
    }

    /// Takes a process into the job, unless it is in it, and with it all it starts
    /// from then on. (Windows refuses one that is in a job of its own.)
    fn take(&self, held: &Held) {
        use windows_sys::Win32::System::JobObjects::{AssignProcessToJobObject, IsProcessInJob};
        let process = held.handle.as_raw_handle();
        // SAFETY: plain Win32 calls on handles of our own; `inside` lives across
        // the call that writes it.
        unsafe {
            let mut inside = 0;
            if IsProcessInJob(process, self.0, &mut inside) == 0 || inside == 0 {
                AssignProcessToJobObject(self.0, process);
            }
        }
    }

    fn terminate(&self) {
        // SAFETY: our own job handle, open until drop.
        unsafe {
            windows_sys::Win32::System::JobObjects::TerminateJobObject(self.0, 1);
        }
    }
}

#[cfg(windows)]
impl Drop for Job {
    fn drop(&mut self) {
        // SAFETY: our own handle, closed once.
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(self.0);
        }
    }
}

/// How often a run looks for what was started outside of its job.
#[cfg(windows)]
const LOOK: Duration = Duration::from_millis(500);

/// A process of a run, held: no other one gets its number meanwhile.
#[cfg(windows)]
struct Held {
    process: Process,
    handle: OwnedHandle,
}

#[cfg(windows)]
impl Held {
    /// The process `handle` is of.
    fn of(pid: u32, handle: OwnedHandle) -> Option<Held> {
        use windows_sys::Win32::Foundation::FILETIME;
        use windows_sys::Win32::System::Threading::GetProcessTimes;
        const NONE: FILETIME = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        let (mut began, mut others) = (NONE, [NONE; 3]);
        let [ended, kernel, user] = &mut others;
        // SAFETY: our own handle, and times that live across the call that writes
        // them.
        let known =
            unsafe { GetProcessTimes(handle.as_raw_handle(), &mut began, ended, kernel, user) };
        // (100 ns since 1601: in seconds since 1970, as in the list of processes.)
        let began = u64::from(began.dwHighDateTime) << 32 | u64::from(began.dwLowDateTime);
        let began = (began / 10_000_000).saturating_sub(11_644_473_600);
        let process = (pid, began);
        (known != 0).then_some(Held { process, handle })
    }

    /// A process as it was listed, unless another has its number by now.
    fn open(process: Process) -> Option<Held> {
        use windows_sys::Win32::System::Threading::{
            OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_QUOTA, PROCESS_SYNCHRONIZE,
            PROCESS_TERMINATE,
        };
        let access = PROCESS_SET_QUOTA
            | PROCESS_TERMINATE
            | PROCESS_QUERY_LIMITED_INFORMATION
            | PROCESS_SYNCHRONIZE;
        // SAFETY: a plain Win32 call; the handle is owned here from then on.
        let handle = unsafe {
            let handle = OpenProcess(access, 0, process.0);
            (!handle.is_null()).then(|| OwnedHandle::from_raw_handle(handle))
        };
        Held::of(process.0, handle?).filter(|held| held.process == process)
    }

    fn ended(&self) -> bool {
        use windows_sys::Win32::Foundation::WAIT_OBJECT_0;
        use windows_sys::Win32::System::Threading::WaitForSingleObject;
        // SAFETY: our own handle; it asks and waits for nothing.
        unsafe { WaitForSingleObject(self.handle.as_raw_handle(), 0) == WAIT_OBJECT_0 }
    }

    /// Ends it at once.
    fn end(&self) {
        // SAFETY: our own handle.
        unsafe {
            windows_sys::Win32::System::Threading::TerminateProcess(self.handle.as_raw_handle(), 1);
        }
    }
}

/// What a run started, by the list of processes. Its job alone does not hold all
/// of it: PowerShell from the Microsoft Store starts its programs outside of every
/// job it is in itself, as other programs from there do, and one that makes a job
/// of its own (cargo) is refused.
#[cfg(windows)]
struct Started {
    /// What ran before the shell did: none of the run's, whatever the clock says.
    before: Vec<Process>,
    shell: Held,
    /// What the shell started and what that did, each behind the one that started
    /// it, as long as it runs.
    found: std::sync::Mutex<Vec<Held>>,
}

#[cfg(windows)]
impl Started {
    fn by(child: &tokio::process::Child, before: Vec<Process>) -> Option<Arc<Started>> {
        // SAFETY: the child's own handle, open while it is borrowed here.
        let handle = unsafe { BorrowedHandle::borrow_raw(child.raw_handle()?) };
        let shell = Held::of(child.id()?, handle.try_clone_to_owned().ok()?)?;
        let found = Default::default();
        Some(Arc::new(Started {
            before,
            shell,
            found,
        }))
    }

    /// Looks for what was started since the last look and takes it into `job`: all
    /// that runs then, and what ended only just.
    fn look(&self, job: Option<&Job>) -> std::sync::MutexGuard<'_, Vec<Held>> {
        let mut found = self.found.lock().unwrap_or_else(|p| p.into_inner());
        // (What had ended before the list is read started nothing after it.)
        let ended = found.iter().filter(|p| p.ended());
        let ended: Vec<u32> = ended.map(|p| p.process.0).collect();
        let roots = std::iter::once(&self.shell).chain(found.iter());
        let roots: Vec<Process> = roots.map(|p| p.process).collect();
        let Some(more) = takeover::started_by(&roots, &self.before) else {
            return found;
        };
        for p in more.into_iter().filter_map(Held::open) {
            if let Some(job) = job {
                job.take(&p);
            }
            found.push(p);
        }
        found.retain(|p| !ended.contains(&p.process.0));
        found
    }
}

/// The looks of a run while it runs; they end with it, however it ends.
#[cfg(windows)]
struct Looks(tokio::task::JoinHandle<()>);

#[cfg(windows)]
impl Drop for Looks {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// A started shell and everything it starts.
pub struct Tree {
    pub child: tokio::process::Child,
    #[cfg(windows)]
    job: Option<Arc<Job>>,
    #[cfg(windows)]
    started: Option<Arc<Started>>,
    #[cfg(unix)]
    group: Option<i32>,
}

impl Tree {
    /// Starts `cmd` in a process group of its own (unix) or a job object
    /// (Windows, no console window).
    pub fn spawn(mut cmd: tokio::process::Command) -> std::io::Result<Tree> {
        #[cfg(unix)]
        cmd.process_group(0);
        #[cfg(windows)]
        cmd.creation_flags(crate::proc::CREATE_NO_WINDOW);
        cmd.kill_on_drop(true);
        #[cfg(windows)]
        let before = takeover::running();
        let child = cmd.spawn()?;
        #[cfg(windows)]
        {
            let job = Job::holding(&child).map(Arc::new);
            if job.is_none() {
                tracing::warn!("a run's process could not be put in a job object");
            }
            let started = Started::by(&child, before);
            Ok(Tree {
                child,
                job,
                started,
            })
        }
        #[cfg(unix)]
        {
            let group = child.id().and_then(|p| i32::try_from(p).ok());
            Ok(Tree { child, group })
        }
        #[cfg(not(any(unix, windows)))]
        Ok(Tree { child })
    }

    /// Looks for what is started while the shell runs, now and then
    /// ([`Started::look`]).
    #[cfg(windows)]
    fn looks(&self) -> Option<Looks> {
        let (job, started) = (self.job.clone(), self.started.clone()?);
        Some(Looks(tokio::spawn(async move {
            loop {
                tokio::time::sleep(LOOK).await;
                let (job, started) = (job.clone(), started.clone());
                let look = move || drop(started.look(job.as_deref()));
                if tokio::task::spawn_blocking(look).await.is_err() {
                    return;
                }
            }
        })))
    }

    /// Ends all that was started, and the job: each by itself, and before what it
    /// started in turn, or a script goes on with its next line once the program it
    /// waits for is gone.
    #[cfg(windows)]
    async fn end_job(&self) {
        let (job, started) = (self.job.clone(), self.started.clone());
        let all = tokio::task::spawn_blocking(move || {
            // (Twice: one may have been starting another.)
            for _ in 0..2 {
                if let Some(started) = &started {
                    started.look(job.as_deref()).iter().for_each(Held::end);
                }
                if let Some(job) = &job {
                    job.terminate();
                }
            }
        });
        let _ = all.await;
    }

    /// Ends the whole tree: asked first (SIGTERM), killed after a grace
    /// period (unix); at once (Windows).
    pub async fn kill(&mut self) {
        #[cfg(unix)]
        if let Some(g) = self.group {
            // SAFETY: plain syscalls on our own process group.
            unsafe {
                libc::killpg(g, libc::SIGTERM);
            }
            let _ = tokio::time::timeout(GRACE, self.child.wait()).await;
            // SAFETY: as above.
            unsafe {
                libc::killpg(g, libc::SIGKILL);
            }
        }
        // (The shell first there, so that it starts nothing more.)
        let _ = self.child.start_kill();
        #[cfg(windows)]
        self.end_job().await;
        let _ = self.child.wait().await;
    }

    /// After the shell ended: whatever it left running in the background
    /// ends too.
    pub async fn sweep(&mut self) {
        #[cfg(unix)]
        if let Some(g) = self.group {
            // SAFETY: plain syscalls on our own process group; signal 0
            // only asks whether anything is left in it.
            let left = unsafe { libc::killpg(g, 0) } == 0;
            if left {
                // SAFETY: as above.
                unsafe {
                    libc::killpg(g, libc::SIGTERM);
                }
                tokio::time::sleep(Duration::from_millis(500)).await;
                // SAFETY: as above.
                unsafe {
                    libc::killpg(g, libc::SIGKILL);
                }
            }
        }
        #[cfg(windows)]
        self.end_job().await;
    }
}

// ─── running ───────────────────────────────────────────────────────────────────

/// How a command ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ending {
    /// By itself, with this exit code (none: a signal ended it).
    Exited(Option<i32>),
    Cancelled,
    TimedOut,
}

/// Where a run's output goes as it arrives.
pub type Sink = Arc<dyn Fn(&[u8]) + Send + Sync>;

async fn until_true(rx: &mut tokio::sync::watch::Receiver<bool>) {
    loop {
        if *rx.borrow_and_update() {
            return;
        }
        if rx.changed().await.is_err() {
            std::future::pending::<()>().await;
        }
    }
}

fn pump<R>(reader: Option<R>, sink: Sink) -> tokio::task::JoinHandle<()>
where
    R: tokio::io::AsyncRead + Unpin + Send + 'static,
{
    tokio::spawn(async move {
        let Some(mut r) = reader else { return };
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            match r.read(&mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(n) => sink(&buf[..n]),
            }
        }
    })
}

/// Runs `command` in `dir` with `shell`, its output (stdout and stderr as
/// they come) into `sink`, until it ends, `cancel` turns true or `deadline`
/// passes; then its whole tree ends.
pub async fn execute(
    shell: &Shell,
    command: &str,
    dir: &Path,
    sink: Sink,
    mut cancel: tokio::sync::watch::Receiver<bool>,
    deadline: tokio::time::Instant,
) -> std::io::Result<Ending> {
    let mut cmd = crate::proc::command(&shell.program);
    cmd.args(shell.args(command))
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    scrub(&mut cmd);
    let mut tree = Tree::spawn(cmd)?;
    #[cfg(windows)]
    let looks = tree.looks();
    let out = pump(tree.child.stdout.take(), sink.clone());
    let err = pump(tree.child.stderr.take(), sink);
    enum Why {
        Exit(std::io::Result<std::process::ExitStatus>),
        Cancel,
        Timeout,
    }
    let why = {
        let wait = tree.child.wait();
        tokio::pin!(wait);
        tokio::select! {
            status = &mut wait => Why::Exit(status),
            _ = until_true(&mut cancel) => Why::Cancel,
            _ = tokio::time::sleep_until(deadline) => Why::Timeout,
        }
    };
    #[cfg(windows)]
    drop(looks);
    let ending = match why {
        Why::Exit(Ok(status)) => {
            tree.sweep().await;
            Ending::Exited(status.code())
        }
        Why::Exit(Err(e)) => {
            tree.kill().await;
            return Err(e);
        }
        Why::Cancel => {
            tree.kill().await;
            Ending::Cancelled
        }
        Why::Timeout => {
            tree.kill().await;
            Ending::TimedOut
        }
    };
    // What it wrote last (a process that escaped the tree may hold a pipe
    // open: never waited on for long).
    let _ = tokio::time::timeout(DRAIN, async {
        let _ = out.await;
        let _ = err.await;
    })
    .await;
    Ok(ending)
}

/// The readiness test's run (docs/PLAN-MACHINES.md Phase 4): a fixed
/// `echo` that works in every shell here, in a scratch folder.
pub const ECHO: &str = "echo machine-run-ok";
/// What it prints.
pub const ECHO_SAYS: &str = "machine-run-ok";

/// Runs [`ECHO`]: its exit code, output and duration.
pub async fn echo() -> Result<(Option<i32>, String, u64), String> {
    let dir = std::env::temp_dir().join(format!("mc-run-echo-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let result = echo_in(&dir).await;
    let _ = std::fs::remove_dir_all(&dir);
    result
}

async fn echo_in(dir: &Path) -> Result<(Option<i32>, String, u64), String> {
    let out = Arc::new(std::sync::Mutex::new(Vec::<u8>::new()));
    let sink_out = out.clone();
    let sink: Sink = Arc::new(move |b: &[u8]| {
        let mut o = sink_out.lock().unwrap_or_else(|e| e.into_inner());
        if o.len() < 64 * 1024 {
            o.extend_from_slice(b);
        }
    });
    let started = std::time::Instant::now();
    let (_tx, rx) = tokio::sync::watch::channel(false);
    let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
    let ending = execute(Shell::here(), ECHO, dir, sink, rx, deadline)
        .await
        .map_err(|e| format!("{} could not start: {e}", Shell::here().kind.label()))?;
    let text = String::from_utf8_lossy(&out.lock().unwrap_or_else(|e| e.into_inner())).into_owned();
    let ms = started.elapsed().as_millis() as u64;
    match ending {
        Ending::Exited(code) => Ok((code, text, ms)),
        Ending::TimedOut => Err("It did not finish within a minute.".into()),
        Ending::Cancelled => Err("It was cancelled.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_shell_gets_the_command_its_own_way() {
        let zsh = Shell {
            kind: ShellKind::Zsh,
            program: "/bin/zsh".into(),
        };
        assert_eq!(
            zsh.args("cargo test"),
            vec![OsString::from("-lc"), "cargo test".into()]
        );
        let sh = Shell {
            kind: ShellKind::Sh,
            program: "/bin/sh".into(),
        };
        assert_eq!(sh.args("make"), vec![OsString::from("-c"), "make".into()]);
        let ps = Shell {
            kind: ShellKind::Pwsh,
            program: "pwsh.exe".into(),
        };
        let args = ps.args("cargo test; echo \"done\"");
        assert_eq!(
            &args[..4],
            &[
                OsString::from("-NoLogo"),
                "-NoProfile".into(),
                "-NonInteractive".into(),
                "-Command".into()
            ]
        );
        // Windows PowerShell is told what PowerShell 7 does by itself: a
        // script on this computer runs (npm is one there).
        let old = Shell {
            kind: ShellKind::Powershell,
            program: "powershell.exe".into(),
        };
        let given: Vec<OsString> = old.args("npm test");
        assert_eq!(given.len(), args.len() + 2);
        assert_eq!(
            &given[3..6],
            &[
                OsString::from("-ExecutionPolicy"),
                "RemoteSigned".into(),
                "-Command".into()
            ]
        );
        // As it is: each argument is quoted for the program as a whole.
        let script = powershell_script("cargo test; echo \"done\"");
        assert_eq!(args[4], OsString::from(&script));
        assert!(
            script.contains("\nInvoke-Expression 'cargo test; echo \"done\"\n$mcRunOk = $?'\n"),
            "{script}"
        );
        assert!(script.contains("exit $global:LASTEXITCODE"));
        assert!(script.ends_with("exit 0\n"));
        // No quote of its own ends it.
        assert_eq!(
            quoted("echo 'it''s'; “Anna’s”"),
            "'echo ''it''''s''; “Anna’’s”'"
        );
        for k in [
            ShellKind::Zsh,
            ShellKind::Bash,
            ShellKind::Sh,
            ShellKind::Pwsh,
            ShellKind::Powershell,
        ] {
            assert_eq!(ShellKind::parse(k.as_str()), Some(k));
        }
        assert!(ShellKind::Pwsh.is_powershell() && !ShellKind::Zsh.is_powershell());
    }

    /// A script of this computer runs in Windows PowerShell, whose own
    /// setting would refuse it: `npm` is one there.
    #[cfg(windows)]
    #[tokio::test]
    async fn windows_powershell_runs_a_script_that_is_here() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("tool.ps1"), "Write-Output 'it ran'\r\n").unwrap();
        let root = std::env::var_os("SystemRoot").unwrap();
        let old = Shell {
            kind: ShellKind::Powershell,
            program: PathBuf::from(root).join(r"System32\WindowsPowerShell\v1.0\powershell.exe"),
        };
        let (s, out) = sink();
        let (_tx, rx) = tokio::sync::watch::channel(false);
        let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
        let ending = execute(&old, r".\tool.ps1", dir.path(), s, rx, deadline).await;
        assert!(matches!(ending, Ok(Ending::Exited(Some(0)))), "{ending:?}");
        let said = String::from_utf8_lossy(&out.lock().unwrap()).into_owned();
        assert!(said.contains("it ran"), "{said}");
    }

    /// What goes wrong in either PowerShell reads as it does on a screen,
    /// never as XML, without progress bars and colours; quotes, new lines
    /// and other alphabets arrive as they were written.
    #[cfg(windows)]
    #[tokio::test]
    async fn powershell_says_what_goes_wrong_in_plain_words() {
        let root = std::env::var_os("SystemRoot").unwrap();
        let old = Shell {
            kind: ShellKind::Powershell,
            program: PathBuf::from(root).join(r"System32\WindowsPowerShell\v1.0\powershell.exe"),
        };
        let command = r#"Write-Progress -Activity 'Copying' -Status 'half'
Write-Output "a ""quoted"" word and a back\slash\"
'Tiếng Việt'
Write-Warning 'careful'
Get-Item 'C:\not\there'
no-such-tool --version"#;
        for shell in [Shell::here().clone(), old] {
            let dir = tempfile::tempdir().unwrap();
            let (s, out) = sink();
            let (_tx, rx) = tokio::sync::watch::channel(false);
            let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
            let ending = execute(&shell, command, dir.path(), s, rx, deadline).await;
            assert!(matches!(ending, Ok(Ending::Exited(Some(1)))), "{ending:?}");
            let said = String::from_utf8_lossy(&out.lock().unwrap()).into_owned();
            for part in [
                r#"a "quoted" word and a back\slash\"#,
                "Tiếng Việt",
                "careful",
                "does not exist",
                "no-such-tool",
            ] {
                assert!(said.contains(part), "{shell:?}: no {part:?} in {said}");
            }
            for not in ["CLIXML", "<Obj", "Copying", "\u{1b}"] {
                assert!(!said.contains(not), "{shell:?}: {not:?} in {said}");
            }
        }
    }

    /// What PowerShell cannot read is quoted as it was written, by the
    /// command's own lines, and a command ends as it did when it was part of the
    /// script itself.
    #[cfg(windows)]
    #[tokio::test]
    async fn powershell_reads_a_command_once_its_output_is_set() {
        let root = std::env::var_os("SystemRoot").unwrap();
        let old = Shell {
            kind: ShellKind::Powershell,
            program: PathBuf::from(root).join(r"System32\WindowsPowerShell\v1.0\powershell.exe"),
        };
        let run = |shell: Shell, command: &'static str| async move {
            let dir = tempfile::tempdir().unwrap();
            let (s, out) = sink();
            let (_tx, rx) = tokio::sync::watch::channel(false);
            let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
            let ending = execute(&shell, command, dir.path(), s, rx, deadline).await;
            let Ok(Ending::Exited(Some(code))) = ending else {
                panic!("{command}: {ending:?}");
            };
            let said = String::from_utf8_lossy(&out.lock().unwrap()).into_owned();
            (code, said)
        };
        for shell in [Shell::here().clone(), old] {
            let (code, said) = run(shell.clone(), "Write-Output 'Tiếng Việt' }").await;
            assert_eq!(code, 1, "{said}");
            assert!(said.contains("Tiếng Việt"), "{shell:?}: {said}");
            assert!(said.contains("Unexpected token '}'"), "{shell:?}: {said}");
            assert!(!said.contains('\u{1b}'), "{shell:?}: {said}");
            for (command, ends) in [
                ("cmd /c exit 7", 7),
                ("exit 5", 5),
                ("& { exit 9 }", 9),
                ("Get-Item C:\\not\\there", 1),
                ("Get-Item C:\\not\\there; 'after'", 0),
                ("throw 'broken'", 1),
                ("return; 'never'", 0),
                (
                    "if (-not (Get-Command mc-none -ErrorAction SilentlyContinue)) { 'none'; return }",
                    0,
                ),
                ("cmd /c exit 4; return", 4),
                ("'it''s' # said", 0),
                ("@'\nhere's one\n'@", 0),
            ] {
                let (code, said) = run(shell.clone(), command).await;
                assert_eq!(code, ends, "{shell:?}: {command}: {said}");
            }
        }
    }

    #[test]
    fn this_computer_has_a_shell_of_its_os() {
        let s = Shell::here();
        if cfg!(windows) {
            assert!(s.kind.is_powershell(), "{s:?}");
        } else if cfg!(target_os = "macos") {
            assert_eq!(s.kind, ShellKind::Zsh);
        }
    }

    #[test]
    fn the_environment_loses_tokens_and_gains_the_marker() {
        let mut cmd = crate::proc::command("x");
        cmd.env("CLAUDE_CODE_OAUTH_TOKEN", "secret")
            .env("ANTHROPIC_API_KEY", "secret")
            .env("MOTHER_CLAUDE_TOKEN", "secret")
            .env("GIT_DIR", "/elsewhere");
        scrub(&mut cmd);
        let envs: Vec<(String, Option<String>)> = cmd
            .as_std()
            .get_envs()
            .map(|(k, v)| {
                (
                    k.to_string_lossy().into_owned(),
                    v.map(|v| v.to_string_lossy().into_owned()),
                )
            })
            .collect();
        let get = |k: &str| envs.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone());
        for gone in [
            "CLAUDE_CODE_OAUTH_TOKEN",
            "ANTHROPIC_API_KEY",
            "MOTHER_CLAUDE_TOKEN",
            "GIT_DIR",
            "MOTHER_CLAUDE_OWNED",
        ] {
            assert_eq!(get(gone), Some(None), "{gone} is removed");
        }
        assert_eq!(get("MOTHER_CLAUDE_RUN"), Some(Some("1".into())));
        // Python writes as everything else does there, unless the user said how.
        let unsaid = cfg!(windows) && std::env::var_os("PYTHONUTF8").is_none();
        assert_eq!(get("PYTHONUTF8"), unsaid.then(|| Some("1".into())));
    }

    fn sink() -> (Sink, Arc<std::sync::Mutex<Vec<u8>>>) {
        let out = Arc::new(std::sync::Mutex::new(Vec::new()));
        let o = out.clone();
        (
            Arc::new(move |b: &[u8]| o.lock().unwrap().extend_from_slice(b)),
            out,
        )
    }

    #[tokio::test]
    async fn a_command_runs_with_its_exit_code_and_output() {
        let dir = tempfile::tempdir().unwrap();
        let (s, out) = sink();
        let (_tx, rx) = tokio::sync::watch::channel(false);
        let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
        let cmd = if cfg!(windows) {
            "echo first; cmd /c exit 7"
        } else {
            "echo first; exit 7"
        };
        let ending = execute(Shell::here(), cmd, dir.path(), s, rx, deadline)
            .await
            .unwrap();
        assert_eq!(ending, Ending::Exited(Some(7)));
        let text = String::from_utf8_lossy(&out.lock().unwrap()).into_owned();
        assert!(text.contains("first"), "{text:?}");
        let (code, text, _) = echo().await.unwrap();
        assert_eq!(code, Some(0));
        assert!(text.contains(ECHO_SAYS), "{text:?}");
    }

    /// Writes `file` after 7 s.
    #[cfg(windows)]
    fn late(file: &str) -> String {
        format!("ping -n 8 127.0.0.1 >nul & echo late>{file}")
    }

    /// Starts a program two seconds in, which starts another ([`late`]) and ends;
    /// the shell ends two seconds after it, with 3.
    #[cfg(windows)]
    fn left_behind(file: &str) -> String {
        format!(
            "Start-Sleep 2; Start-Process -WindowStyle Hidden cmd -ArgumentList '/c','start /b \
             cmd /c \"{}\" & ping -n 3 127.0.0.1 >nul'; Start-Sleep 4; exit 3",
            late(file)
        )
    }

    /// Nothing of a run that ended just now goes on: past the 7 s of [`late`] it
    /// had written its file.
    #[cfg(windows)]
    async fn nothing_goes_on(dir: &Path, command: &str) {
        let over = std::time::SystemTime::now();
        tokio::time::sleep(Duration::from_secs(8)).await;
        if let Some(file) = std::fs::read_dir(dir).unwrap().next() {
            let at = file.unwrap().metadata().unwrap().modified().unwrap();
            let after = at.duration_since(over);
            panic!("written {after:?} after the run ended: {command}");
        }
    }

    /// What a command left running ends with it, by a cancel or when its shell is
    /// done: a program of Windows' own, which PowerShell from the Microsoft Store
    /// starts outside of the run's job, as well as another shell — and what such a
    /// program started, once that has ended itself.
    #[cfg(windows)]
    #[tokio::test]
    async fn what_a_shell_started_outside_of_its_job_ends_with_the_run() {
        let behind = format!(
            "Start-Process -WindowStyle Hidden cmd -ArgumentList '/c','{}'",
            late("b.txt")
        );
        // (The last two: their shell ends by itself, and leaves it behind.)
        let left = Ending::Exited(Some(3));
        let commands = [
            (format!("cmd /c '{}'", late("a.txt")), Ending::Cancelled),
            (format!("{behind}; Start-Sleep 1; exit 3"), left),
            (left_behind("c.txt"), left),
        ];
        let runs = commands.map(|(command, ending)| async move {
            let dir = tempfile::tempdir().unwrap();
            let (s, _) = sink();
            let (tx, rx) = tokio::sync::watch::channel(false);
            let deadline = tokio::time::Instant::now() + Duration::from_secs(60);
            let stop = tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(3500)).await;
                tx.send_replace(ending == Ending::Cancelled);
                std::future::pending::<()>().await;
            });
            let ended = execute(Shell::here(), &command, dir.path(), s, rx, deadline).await;
            stop.abort();
            assert_eq!(ended.unwrap(), ending, "{command}");
            nothing_goes_on(dir.path(), &command).await;
        });
        futures_util::future::join_all(runs).await;
    }

    /// Windows keeps a program out of the run's job that has made one of its own, as
    /// cargo does: it ends with the run all the same, and so does what it left
    /// behind.
    #[cfg(windows)]
    #[tokio::test]
    async fn what_no_job_holds_ends_with_the_run() {
        let dir = tempfile::tempdir().unwrap();
        let command = left_behind("d.txt");
        let mut cmd = crate::proc::command(&Shell::here().program);
        cmd.args(Shell::here().args(&command))
            .current_dir(dir.path())
            .creation_flags(crate::proc::CREATE_NO_WINDOW)
            .kill_on_drop(true);
        let before = takeover::running();
        let child = cmd.spawn().unwrap();
        let (job, started) = (None, Started::by(&child, before));
        let mut tree = Tree {
            child,
            job,
            started,
        };
        let looks = tree.looks();
        assert_eq!(tree.child.wait().await.unwrap().code(), Some(3));
        drop(looks);
        tree.sweep().await;
        nothing_goes_on(dir.path(), &command).await;
    }

    /// A cancel and a timeout end the shell and what it started: a grand-
    /// child that would write a file a moment later never does.
    #[tokio::test]
    async fn a_cancel_or_a_timeout_ends_the_whole_tree() {
        for timeout in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let marker = dir.path().join("late.txt");
            let cmd = if cfg!(windows) {
                format!(
                    "Start-Process -NoNewWindow -FilePath '{}' -ArgumentList '-NoProfile','-Command','Start-Sleep -Seconds 6; Set-Content -Path ''{}'' -Value late'; Start-Sleep -Seconds 60",
                    Shell::here().program.display(),
                    marker.display()
                )
            } else {
                format!("(sleep 6; echo late > '{}') & sleep 60", marker.display())
            };
            let (s, _) = sink();
            let (tx, rx) = tokio::sync::watch::channel(false);
            let deadline = tokio::time::Instant::now()
                + if timeout {
                    Duration::from_millis(3500)
                } else {
                    Duration::from_secs(120)
                };
            let started = std::time::Instant::now();
            let run = tokio::spawn({
                let dir = dir.path().to_path_buf();
                async move { execute(Shell::here(), &cmd, &dir, s, rx, deadline).await }
            });
            if !timeout {
                tokio::time::sleep(Duration::from_millis(3500)).await;
                tx.send_replace(true);
            }
            let ending = run.await.unwrap().unwrap();
            assert_eq!(
                ending,
                if timeout {
                    Ending::TimedOut
                } else {
                    Ending::Cancelled
                }
            );
            assert!(
                started.elapsed() < Duration::from_secs(30),
                "it ended early"
            );
            // Past the grandchild's 6 s: had it survived, it wrote the file.
            tokio::time::sleep(Duration::from_secs(5)).await;
            assert!(
                !marker.exists(),
                "the grandchild was ended too (timeout: {timeout})"
            );
        }
    }
}
