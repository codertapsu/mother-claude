//! Mother Claude — Tauri application entry point.
//!
//! The desktop shell hosts an Angular webview and (in later commits) spawns the
//! embedded axum server that serves the same dashboard to LAN/mobile clients.
//!
//! NOTE: dashboard *data* must flow through the embedded HTTP/WS server so the
//! desktop webview and phone browsers share one code path. Tauri `invoke` is
//! reserved for desktop-only OS concerns (e.g. the Full Disk Access check below).

use tauri::Manager;
use tracing_subscriber::EnvFilter;

pub mod autostart;
pub mod bridge;
pub mod chatgpt;
pub mod claude;
pub mod extension;
pub mod leftovers;
pub mod machines;
pub mod mcp;
pub mod orchestration;
pub mod pages;
pub mod pending;
pub mod permissions;
pub mod persist;
pub mod proc;
pub mod quit;
pub mod server;
pub mod state;
mod tray;
pub mod user_file;

use server::auth::Auth;
use state::{Inner, ServerConfig};

/// First-run check: can the app read `~/.claude/projects`? On packaged macOS
/// builds this requires Full Disk Access (a separate TCC grant from the dev
/// terminal). Exposed over `invoke` because it is a desktop-only OS concern.
#[tauri::command]
fn check_full_disk_access() -> bool {
    permissions::full_disk_access_granted()
}

/// The list of OS permissions and their current state (for the onboarding UI).
#[tauri::command]
fn permissions_status() -> Vec<permissions::PermissionInfo> {
    permissions::status()
}

/// Open a System Settings privacy pane by id (e.g. `full-disk-access`).
#[tauri::command]
fn open_settings_pane(pane_id: String) -> Result<(), String> {
    permissions::open_settings_pane(&pane_id)
}

/// Reveal the app bundle in Finder so the user can add it to a permission list.
#[tauri::command]
fn reveal_app_in_finder() -> Result<(), String> {
    permissions::reveal_in_finder()
}

/// The app bundle path, shown in the onboarding guide.
#[tauri::command]
fn app_location() -> String {
    permissions::app_location()
}

/// Desktop-only: the system's folder picker (an OS concern), for a team's
/// project and its folders. Opens at `start` when that is a folder; the
/// chosen folder, or `None` when the person cancels.
#[tauri::command]
async fn pick_folder(app: tauri::AppHandle, start: Option<String>) -> Option<String> {
    use tauri::Manager;
    use tauri_plugin_dialog::DialogExt;
    let (tx, rx) = tokio::sync::oneshot::channel();
    let mut dialog = app.dialog().file();
    if let Some(window) = app.get_webview_window("main") {
        dialog = dialog.set_parent(&window);
    }
    let start = start.map(std::path::PathBuf::from);
    if let Some(dir) = start.filter(|p| p.is_absolute() && p.is_dir()) {
        dialog = dialog.set_directory(dir);
    }
    dialog.pick_folder(move |picked| {
        let path = picked.and_then(|p| p.into_path().ok());
        let _ = tx.send(path.map(|p| p.to_string_lossy().into_owned()));
    });
    rx.await.ok().flatten()
}

/// Desktop-only: save `text`, or a picture (`data`, in base64), as a file the
/// person chooses in the system's Save dialog, suggesting `name` (an OS
/// concern, as the folder picker is: the window's own downloads go nowhere on
/// macOS) — a team template exported to a file, a text or a picture a team
/// delivered. Never into an account's config directory or Mother
/// Claude's data folder (`user_file`). Where it went, or `None` when the
/// person cancels.
#[tauri::command]
async fn save_file(
    app: tauri::AppHandle,
    state: tauri::State<'_, state::AppState>,
    name: String,
    text: Option<String>,
    data: Option<String>,
) -> Result<Option<String>, String> {
    let bytes = user_file::content(text, data)?;
    let Some(path) = save_place(&app, &state, &name).await? else {
        return Ok(None);
    };
    let target = path.clone();
    tokio::task::spawn_blocking(move || user_file::write(&target, &bytes))
        .await
        .map_err(|e| format!("Could not save the file: {e}"))??;
    Ok(Some(path.to_string_lossy().into_owned()))
}

/// The place the person chooses in the system's Save dialog for a file called
/// `name`: never inside an account's config directory or Mother Claude's
/// data folder. `None`: they cancelled.
async fn save_place(
    app: &tauri::AppHandle,
    state: &state::AppState,
    name: &str,
) -> Result<Option<std::path::PathBuf>, String> {
    use tauri::Manager;
    use tauri_plugin_dialog::DialogExt;
    let suggested = user_file::suggested_name(name);
    let json = suggested.to_ascii_lowercase().ends_with(".json");
    let (tx, rx) = tokio::sync::oneshot::channel();
    let mut dialog = app.dialog().file().set_file_name(suggested);
    if json {
        dialog = dialog.add_filter("JSON", &["json"]);
    }
    if let Some(window) = app.get_webview_window("main") {
        dialog = dialog.set_parent(&window);
    }
    dialog.save_file(move |picked| {
        let _ = tx.send(picked.and_then(|p| p.into_path().ok()));
    });
    let Some(path) = rx.await.ok().flatten() else {
        return Ok(None);
    };
    user_file::check_place(&path, &orchestration::projects::reserved(state))?;
    Ok(Some(path))
}

/// Desktop-only: save the file `url` stands for — a film or another file of a
/// team's results, too large to pass through the window — where the person
/// chooses. `url` is an address this window was given (`server::media`), never
/// a path. Where it went, or `None` when the person cancels.
#[tauri::command]
async fn save_media(
    app: tauri::AppHandle,
    state: tauri::State<'_, state::AppState>,
    url: String,
) -> Result<Option<String>, String> {
    let gone = || "This address of the file has ended: open it again.".to_string();
    let file = state.media.for_desktop(&url).ok_or_else(gone)?;
    let Some(path) = save_place(&app, &state, &file.name).await? else {
        return Ok(None);
    };
    // (The dialog may have been open for long.)
    let (st, target) = (state.inner().clone(), path.clone());
    let still = move || st.media.for_desktop(&url).is_some();
    if !still() {
        return Err(gone());
    }
    tokio::task::spawn_blocking(move || user_file::copy(&file.path, &target, still))
        .await
        .map_err(|e| format!("Could not save the file: {e}"))??;
    Ok(Some(path.to_string_lossy().into_owned()))
}

/// Desktop-only: open the web page of a link the person pressed in their
/// browser (an OS concern: the window opens no second one, so a link that asks
/// for one did nothing).
#[tauri::command]
fn open_link(state: tauri::State<'_, state::AppState>, url: String) -> Result<(), String> {
    use claude::browser::{Browser, Link};
    let link = Link::pressed(&url).ok_or("That is not a web page's address.")?;
    let opened = state.opener.open(Browser::Default, &link);
    opened.map_err(|e| e.to_string())
}

/// Desktop-only: how the webview should reach the embedded dashboard server
/// (host, port, scheme, and the API token). This is the one piece of bootstrap
/// data the webview needs before it can talk to the server over HTTP/WS.
#[tauri::command]
fn server_info(state: tauri::State<'_, state::AppState>) -> serde_json::Value {
    // The desktop webview always talks to the loopback HTTP endpoint (served
    // regardless of LAN TLS), so there is no self-signed-cert friction.
    serde_json::json!({
        "host": "127.0.0.1",
        "port": state.config.port,
        "scheme": "http",
        "token": state.auth.token,
    })
}

fn init_tracing() {
    let mut filter = EnvFilter::try_from_env("MOTHER_CLAUDE_LOG")
        .or_else(|_| EnvFilter::try_new("info"))
        .unwrap_or_default();
    // Log hygiene: the WebSocket library traces whole frames (the first one
    // carries a token), so it never logs below info, whatever the filter says.
    for directive in ["tungstenite=info", "tokio_tungstenite=info"] {
        if let Ok(d) = directive.parse() {
            filter = filter.add_directive(d);
        }
    }
    let _ = tracing_subscriber::fmt().with_env_filter(filter).try_init();
}

/// True if `bin` is an executable file in one of the current `PATH` directories.
#[cfg(unix)]
fn on_path(bin: &str) -> bool {
    std::env::var_os("PATH")
        .map(|p| {
            std::env::split_paths(&p)
                .any(|dir| !dir.as_os_str().is_empty() && dir.join(bin).is_file())
        })
        .unwrap_or(false)
}

/// The `PATH` from the user's interactive login shell, or `None`.
///
/// We need *interactive* + *login* (`-ilc`) because version managers like nvm /
/// fnm / volta inject their bin dir from `.zshrc`/`.bashrc` (interactive), not
/// just the login profile. The value is wrapped in unique markers so shell-init
/// banners or terminal-integration escape sequences printed by the rc files
/// don't corrupt it, and the query runs on a worker thread with a timeout so a
/// misbehaving rc file can't hang startup.
#[cfg(unix)]
fn login_shell_path() -> Option<String> {
    use std::sync::mpsc;
    use std::time::Duration;

    const MARK: &str = "@@MCPATH@@";
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_string());
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let out = crate::proc::std_command(&shell)
            .args(["-ilc", &format!("printf '{MARK}%s{MARK}' \"$PATH\"")])
            .stdin(std::process::Stdio::null())
            .output();
        let _ = tx.send(out);
    });
    let out = rx.recv_timeout(Duration::from_secs(4)).ok()?.ok()?;
    if !out.status.success() {
        return None;
    }
    extract_marked(&String::from_utf8_lossy(&out.stdout), MARK)
}

/// Pull the value printed between two `mark` delimiters, ignoring any
/// shell-init banner or terminal-integration escape codes printed around it.
#[cfg(unix)]
fn extract_marked(s: &str, mark: &str) -> Option<String> {
    s.split(mark)
        .nth(1)
        .filter(|p| !p.is_empty())
        .map(str::to_string)
}

/// Recover a usable `PATH` for a GUI launch.
///
/// macOS/Linux apps launched from Finder/Dock inherit a minimal `PATH`
/// (`/usr/bin:/bin:/usr/sbin:/sbin`), not the user's shell `PATH` — so spawning
/// `claude` or `node` fails with "failed to spawn". When they aren't already
/// resolvable (the packaged case; in `tauri dev` they are, so this is a no-op),
/// merge the login-shell `PATH` plus common install dirs into this process's
/// `PATH`. Call before any subprocess is spawned.
#[cfg(unix)]
fn recover_path_for_gui() {
    use std::collections::HashSet;

    // Fast path: in dev the inherited PATH already resolves both, so skip the
    // (slowish) interactive-shell query entirely.
    if on_path("claude") && on_path("node") {
        return;
    }

    let mut dirs: Vec<String> = Vec::new();
    if let Some(p) = login_shell_path() {
        dirs.extend(p.split(':').filter(|s| !s.is_empty()).map(str::to_string));
    }
    // Fallback common locations (covers claude/node even if the shell query fails).
    if let Some(home) = claude::user_home_dir() {
        for rel in [".local/bin", ".claude/local", ".bun/bin", ".cargo/bin"] {
            dirs.push(home.join(rel).to_string_lossy().into_owned());
        }
    }
    for d in ["/opt/homebrew/bin", "/opt/homebrew/sbin", "/usr/local/bin"] {
        dirs.push(d.to_string());
    }
    if let Ok(existing) = std::env::var("PATH") {
        dirs.extend(
            existing
                .split(':')
                .filter(|s| !s.is_empty())
                .map(str::to_string),
        );
    }

    let mut seen = HashSet::new();
    let merged: Vec<String> = dirs
        .into_iter()
        .filter(|d| seen.insert(d.clone()))
        .collect();
    if !merged.is_empty() {
        // Safe: run() is still single-threaded here (before the server starts).
        std::env::set_var("PATH", merged.join(":"));
        tracing::info!(
            resolved_claude = on_path("claude"),
            "recovered PATH for GUI launch"
        );
    }
}

/// Mother Claude was opened again while it runs (`tauri-plugin-single-
/// instance`): that launch has exited, and this one shows its window, in
/// front — unless the launch was the sign-in start (`--tray`), which stays
/// quiet.
#[cfg(desktop)]
fn second_launch<R: tauri::Runtime>(app: &tauri::AppHandle<R>, argv: &[String]) {
    if quiet_launch(argv) {
        tracing::info!("started at sign-in while already running: nothing to show");
        return;
    }
    tracing::info!("opened again: showing the window");
    tray::show_main(app);
}

/// Whether a launch's arguments (its program first) are the sign-in start,
/// which shows no window.
fn quiet_launch(argv: &[String]) -> bool {
    argv.iter().skip(1).any(|a| a == autostart::TRAY_ARG)
}

/// Build and run the Tauri application.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    init_tracing();
    #[cfg(unix)]
    recover_path_for_gui();

    let home = match claude::ClaudeHome::resolve() {
        Ok(h) => h,
        Err(e) => {
            tracing::error!(error = %e, "could not resolve Claude config dir");
            claude::ClaudeHome::with_base(
                claude::user_home_dir().unwrap_or_default().join(".claude"),
            )
        }
    };
    let app_state = Inner::new(home, ServerConfig::from_env(), Auth::load_or_create());
    // Sign-in links open for real only in the app (the opener records
    // otherwise, so no test opens a browser).
    app_state.opener.open_for_real();
    // Machines' fixes may open System Settings and ask for an administrator.
    app_state.machines.enable_fixes();
    // A session moved here starts with `claude` (tests only record it).
    app_state.machines.enable_resumes();
    // So does a task another computer hands over (tests record it too).
    app_state.machines.enable_task_sessions();
    // Code sync watches its projects (tests drive its steps by hand).
    app_state.machines.enable_sync_watch();
    // Copies are kept current after each turn (tests drive their rounds).
    app_state.machines.enable_copies();
    // What this computer has: its programs are asked for their versions.
    app_state.machines.resources.enable_for_real();
    // *Start Mother Claude when you sign in, in the tray*: the switch writes
    // the system's login item (tests only record it), and a run the login
    // item started has no window, only a tray icon.
    app_state.autostart.enable_for_real();
    // The ChatGPT app's Codex (a test uses its own stand-in).
    app_state.chatgpt.enable_for_real();
    // The Plugins page reads Anthropic's directory, GitHub's releases and what
    // the Claude app has here (tests name stand-ins).
    app_state.plugin_directory.enable_for_real();
    app_state.extensions.reads.enable_for_real();
    // Claude Code is asked for its list of models (never in a test).
    app_state.model_list.enable_for_real();
    // Public pages are read in this computer's own browser, out of sight (a
    // test names a stand-in).
    app_state.pages.enable_for_real();
    // A deleted conversation's temporary files go too (tests name their own).
    app_state.claude_temp.enable_for_real();
    let in_tray = std::env::args().any(|a| a == autostart::TRAY_ARG);
    if in_tray {
        app_state.autostart.note_started_in_tray();
    }
    let exit_state = app_state.clone();

    let builder = tauri::Builder::default();
    // One Mother Claude at a time, registered first so a second launch exits
    // before anything of it starts (its server, its Machines endpoint, its
    // window): the one already running answers it (`second_launch`).
    #[cfg(desktop)]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
        second_launch(app, &argv)
    }));
    // A Mac: Tauri's own menu but for *Quit*, which asks first (`quit.rs`).
    #[cfg(target_os = "macos")]
    let builder = builder.menu(quit::app_menu).on_menu_event(|app, event| {
        if event.id() == quit::MENU_QUIT {
            quit::request(app);
        }
    });
    builder
        .manage(app_state.clone())
        .plugin(tauri_plugin_process::init())
        // *Ask before quitting*'s dialog (`quit.rs`).
        .plugin(tauri_plugin_dialog::init())
        .setup(move |app| {
            // In-app auto-updater (desktop-only). It checks the GitHub Release
            // `latest.json` against this build's version; the UI drives
            // download/install/relaunch. See docs/AUTOUPDATE.md.
            #[cfg(desktop)]
            app.handle()
                .plugin(tauri_plugin_updater::Builder::new().build())?;

            // The window is made hidden (tauri.conf.json): shown at once,
            // unless the app started at sign-in, in the tray.
            if in_tray {
                #[cfg(target_os = "macos")]
                app.set_activation_policy(tauri::ActivationPolicy::Accessory);
                tray::build(app)?;
                tracing::info!("started in the tray");
            } else if let Some(window) = app.get_webview_window("main") {
                window.show()?;
            }

            // In a packaged build the Path A sidecar is bundled under the app's
            // resource dir; point the control layer at it so owned sessions use
            // it automatically. In dev, control.rs falls back to the repo copy.
            // On Windows Tauri gives the resource dir as a verbatim `\\?\C:\…`
            // path, which Node cannot start a script from (the bridge host
            // beside the sidecar died at once): its plain form names the same
            // folder.
            if let Ok(resource_dir) = app.path().resource_dir() {
                let resource_dir = claude::paths::plain(&resource_dir);
                let bundled = resource_dir.join("sidecar/dist/agent-bridge.js");
                if bundled.is_file() {
                    std::env::set_var("MOTHER_CLAUDE_SIDECAR_PATH", &bundled);
                    tracing::info!(path = %bundled.display(), "using bundled Path A sidecar");
                }
            }

            // What earlier updates left in the temp folder.
            #[cfg(windows)]
            leftovers::sweep_later(app.package_info());

            // The dashboard server shares the Tokio runtime so its broadcast bus
            // can feed both the webview and LAN clients over one path.
            tauri::async_runtime::spawn(async move {
                if let Err(e) = server::serve(app_state).await {
                    tracing::error!(error = %e, "embedded server stopped");
                }
            });
            Ok(())
        })
        .on_window_event(move |window, event| {
            let tauri::WindowEvent::CloseRequested { api, .. } = event else {
                return;
            };
            if window.label() != "main" {
                return;
            }
            // Started in the tray: closing the window hides it, and the app
            // goes on serving (*Quit* is in the tray's menu).
            if in_tray {
                api.prevent_close();
                tray::hide_main(window);
                return;
            }
            // Closing the window quits the app: ask first, while the
            // setting says so (`quit.rs`).
            if window
                .try_state::<state::AppState>()
                .is_some_and(|s| s.quit.ask())
            {
                api.prevent_close();
                quit::request(window.app_handle());
            }
        })
        .invoke_handler(tauri::generate_handler![
            check_full_disk_access,
            permissions_status,
            open_settings_pane,
            reveal_app_in_finder,
            app_location,
            server_info,
            pick_folder,
            save_file,
            save_media,
            open_link,
            // The tray menu's language (an OS concern: its labels).
            tray::tray_language
        ])
        .build(tauri::generate_context!())
        .expect("error while building Mother Claude")
        .run(move |_app, event| {
            // A Mac: the Dock icon (or opening the app again) shows the
            // window a tray start hid.
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen {
                has_visible_windows: false,
                ..
            } = event
            {
                tray::show_main(_app);
            }
            if let tauri::RunEvent::Exit = event {
                // Keep the transcript index's progress for the next launch
                // (it is otherwise checkpointed every 30 s while dirty).
                exit_state.index.persist(true);
                // A plan-usage helper mid-read exits cleanly (its pidfile
                // goes with it) instead of being killed with the runtime.
                claude::usage::shutdown(&exit_state);
                // What changed of the ChatGPT conversations a moment ago.
                exit_state.chatgpt.save_now();
            }
        });
}

#[cfg(all(test, unix))]
mod tests {
    use super::extract_marked;

    const MARK: &str = "@@MCPATH@@";

    #[test]
    fn extracts_path_through_shell_init_noise() {
        // Real zsh/iTerm output prints shell-integration escape codes and banners
        // around the value; the markers must still isolate the PATH exactly.
        let noisy = "\x1b]1337;ShellIntegrationVersion=14\x07banner line\n\
                     @@MCPATH@@/Users/me/.local/bin:/Users/me/.nvm/versions/node/v24.15.0/bin:/opt/homebrew/bin@@MCPATH@@";
        assert_eq!(
            extract_marked(noisy, MARK).as_deref(),
            Some(
                "/Users/me/.local/bin:/Users/me/.nvm/versions/node/v24.15.0/bin:/opt/homebrew/bin"
            ),
        );
    }

    #[test]
    fn returns_none_when_absent_or_empty() {
        assert_eq!(extract_marked("no markers at all", MARK), None);
        assert_eq!(extract_marked("@@MCPATH@@@@MCPATH@@", MARK), None);
    }
}

#[cfg(test)]
mod launch_tests {
    use super::quiet_launch;

    fn argv(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn only_the_sign_in_start_opens_again_quietly() {
        let exe = r"C:\Program Files\Mother Claude\mother-claude.exe";
        assert!(quiet_launch(&argv(&[exe, "--tray"])));
        assert!(!quiet_launch(&argv(&[exe])));
        assert!(!quiet_launch(&argv(&[])));
        // The program itself is never read as the flag.
        assert!(!quiet_launch(&argv(&["--tray"])));
        assert!(!quiet_launch(&argv(&[exe, "--trayx"])));
    }
}
