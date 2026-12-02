//! *Ask before quitting* (Settings › Startup and quitting): on by default,
//! the desktop app asks before a shortcut or its window's close button quits
//! it — ⌘Q and ⌘W on a Mac, the close button and Alt+F4 on Windows — in a
//! native dialog (*Quit* / *Cancel*), so a stray key doesn't drop the phones
//! and computers connected to it, nor leave the sessions it started out of
//! reach.
//!
//! * **The setting is ours**: `<app data>/quit.json` (0600, atomic, read
//!   field by field; absent: on), `GET /api/app/quit` (anyone signed in) and
//!   `PUT` (the desktop only, audited). The window keeps its own choices in
//!   its own storage, which can't be read here, so this one lives with the
//!   server, as the login item's switch does (`autostart`).
//! * **The ways in** (`lib.rs`): the window's close request — unless the app
//!   started in the tray, where closing only hides the window — and, on a
//!   Mac, the app menu's *Quit*, which is ours ([`app_menu`]): the system's
//!   own quits without asking anyone (tao answers no
//!   `applicationShouldTerminate`). The tray's *Quit*, an update's restart,
//!   signing out and shutting down quit as before (on Windows tao ends the
//!   app on `WM_ENDSESSION` without a close request).
//! * **One dialog at a time**, in the language the window shows
//!   (`tray::tray_language` tells it; English until then), saying how many
//!   sessions Mother Claude started are busy.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::claude::model::SessionStatus;
use crate::server::auth::{Authed, DesktopOnly};
use crate::server::devices::audit::AuditEntry;
use crate::server::error::{ApiError, ApiResult};
use crate::server::routes::Body;
use crate::state::AppState;

/// The file, in the app data dir.
pub const FILE: &str = "quit.json";
/// The app menu's *Quit* (a Mac).
pub const MENU_QUIT: &str = "mc-quit";

/// Whether quitting asks first, and the dialog that may be open.
#[derive(Debug)]
pub struct QuitGuard {
    path: Option<PathBuf>,
    ask: AtomicBool,
    /// A dialog is open: another request waits for its answer.
    asking: AtomicBool,
    /// The language the window shows (`tray_language`).
    lang: Mutex<String>,
}

impl Default for QuitGuard {
    fn default() -> Self {
        Self::load(None)
    }
}

impl QuitGuard {
    /// Reads the setting (`data_dir: None`: kept in memory only, for tests).
    pub fn load(data_dir: Option<&Path>) -> Self {
        let path = data_dir.map(|d| d.join(FILE));
        let ask = path
            .as_deref()
            .and_then(crate::persist::read_json::<Value>)
            .and_then(|v| v.get("ask").and_then(Value::as_bool))
            .unwrap_or(true);
        Self {
            path,
            ask: AtomicBool::new(ask),
            asking: AtomicBool::new(false),
            lang: Mutex::new("en".into()),
        }
    }

    /// Quitting asks first.
    pub fn ask(&self) -> bool {
        self.ask.load(Ordering::Acquire)
    }

    /// Asks first, or not; kept for the next launch.
    pub fn set_ask(&self, ask: bool) -> std::io::Result<()> {
        if let Some(p) = &self.path {
            crate::persist::write_json_private(p, &json!({ "ask": ask }))?;
        }
        self.ask.store(ask, Ordering::Release);
        Ok(())
    }

    /// This request may open the dialog (none is open).
    pub fn begin(&self) -> bool {
        !self.asking.swap(true, Ordering::AcqRel)
    }

    /// The dialog closed.
    pub fn end(&self) {
        self.asking.store(false, Ordering::Release);
    }

    /// The window shows `lang` now.
    pub fn set_language(&self, lang: &str) {
        if let Ok(mut l) = self.lang.lock() {
            *l = lang.to_string();
        }
    }

    pub fn language(&self) -> String {
        self.lang
            .lock()
            .map(|l| l.clone())
            .unwrap_or_else(|_| "en".into())
    }
}

// ─── the words ───────────────────────────────────────────────────────────────

/// What the dialog and the menu say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Words {
    pub title: String,
    pub body: String,
    pub quit: String,
    pub cancel: String,
}

/// The app menu's *Quit* in `lang`.
pub fn menu_label(lang: &str) -> &'static str {
    match lang {
        "vi" => "Thoát Mother Claude",
        _ => "Quit Mother Claude",
    }
}

/// The dialog in `lang` (English for one it does not speak), naming this
/// computer as the window does (`mac`: a Mac, else a PC) and how many
/// sessions Mother Claude started are busy.
pub fn words(lang: &str, mac: bool, busy: usize) -> Words {
    match lang {
        "vi" => {
            let computer = if mac { "máy Mac" } else { "máy PC" };
            let busy = match busy {
                0 => String::new(),
                n => format!(" Hiện có {n} phiên do Mother Claude khởi động đang làm việc."),
            };
            Words {
                title: "Thoát Mother Claude?".into(),
                body: format!(
                    "Điện thoại và các máy tính khác của bạn sẽ mất kết nối với {computer} này, \
                     và các phiên Mother Claude đã khởi động sẽ không nhận được tin nhắn cho \
                     đến khi bạn mở lại ứng dụng.{busy}\n\nBạn có thể tắt câu hỏi này trong \
                     Cài đặt › Khởi động và thoát."
                ),
                quit: "Thoát".into(),
                cancel: "Hủy".into(),
            }
        }
        _ => {
            let computer = if mac { "Mac" } else { "PC" };
            let busy = match busy {
                0 => String::new(),
                1 => " 1 session Mother Claude started is busy right now.".to_string(),
                n => format!(" {n} sessions Mother Claude started are busy right now."),
            };
            Words {
                title: "Quit Mother Claude?".into(),
                body: format!(
                    "Your phone and your other computers lose their connection to this \
                     {computer}, and the sessions Mother Claude started can't take messages \
                     until you open it again.{busy}\n\nTurn this question off in Settings › \
                     Startup and quitting."
                ),
                quit: "Quit".into(),
                cancel: "Cancel".into(),
            }
        }
    }
}

/// How many sessions Mother Claude started are busy: working, starting,
/// waiting for an answer or running background work (`None`: the list is
/// being written right now).
fn busy_sessions(state: &AppState) -> Option<usize> {
    let snap = state.snapshot.try_read().ok()?;
    Some(
        snap.sessions
            .iter()
            .filter(|s| {
                s.owned
                    && s.live
                    && matches!(
                        s.status,
                        SessionStatus::Working
                            | SessionStatus::Starting
                            | SessionStatus::Waiting
                            | SessionStatus::Background
                    )
            })
            .count(),
    )
}

// ─── the desktop: the menu, the dialog ───────────────────────────────────────

/// Tauri's own menu for a Mac (`Menu::default`), but for *Quit*: ours, so it
/// asks first ([`MENU_QUIT`], ⌘Q). Its item is kept to follow the window's
/// language.
#[cfg(target_os = "macos")]
pub fn app_menu<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
) -> tauri::Result<tauri::menu::Menu<R>> {
    use tauri::menu::{AboutMetadata, Menu, MenuItem, PredefinedMenuItem, Submenu};
    use tauri::Manager;

    let pkg = app.package_info();
    let config = app.config();
    let about = AboutMetadata {
        name: Some(pkg.name.clone()),
        version: Some(pkg.version.to_string()),
        copyright: config.bundle.copyright.clone(),
        authors: config.bundle.publisher.clone().map(|p| vec![p]),
        ..Default::default()
    };
    let quit = MenuItem::with_id(app, MENU_QUIT, menu_label("en"), true, Some("CmdOrCtrl+Q"))?;
    app.manage(QuitItem(quit.clone()));
    Menu::with_items(
        app,
        &[
            &Submenu::with_items(
                app,
                pkg.name.clone(),
                true,
                &[
                    &PredefinedMenuItem::about(app, None, Some(about))?,
                    &PredefinedMenuItem::separator(app)?,
                    &PredefinedMenuItem::services(app, None)?,
                    &PredefinedMenuItem::separator(app)?,
                    &PredefinedMenuItem::hide(app, None)?,
                    &PredefinedMenuItem::hide_others(app, None)?,
                    &PredefinedMenuItem::separator(app)?,
                    &quit,
                ],
            )?,
            &Submenu::with_items(
                app,
                "File",
                true,
                &[&PredefinedMenuItem::close_window(app, None)?],
            )?,
            &Submenu::with_items(
                app,
                "Edit",
                true,
                &[
                    &PredefinedMenuItem::undo(app, None)?,
                    &PredefinedMenuItem::redo(app, None)?,
                    &PredefinedMenuItem::separator(app)?,
                    &PredefinedMenuItem::cut(app, None)?,
                    &PredefinedMenuItem::copy(app, None)?,
                    &PredefinedMenuItem::paste(app, None)?,
                    &PredefinedMenuItem::select_all(app, None)?,
                ],
            )?,
            &Submenu::with_items(
                app,
                "View",
                true,
                &[&PredefinedMenuItem::fullscreen(app, None)?],
            )?,
            &Submenu::with_id_and_items(
                app,
                tauri::menu::WINDOW_SUBMENU_ID,
                "Window",
                true,
                &[
                    &PredefinedMenuItem::minimize(app, None)?,
                    &PredefinedMenuItem::maximize(app, None)?,
                    &PredefinedMenuItem::separator(app)?,
                    &PredefinedMenuItem::close_window(app, None)?,
                ],
            )?,
            &Submenu::with_id_and_items(app, tauri::menu::HELP_SUBMENU_ID, "Help", true, &[])?,
        ],
    )
}

/// The app menu's *Quit*, kept to follow the window's language.
#[cfg(target_os = "macos")]
struct QuitItem<R: tauri::Runtime>(tauri::menu::MenuItem<R>);

/// The window shows `lang` now: the dialog speaks it, and so does the menu's
/// *Quit* on a Mac.
pub fn set_language<R: tauri::Runtime>(app: &tauri::AppHandle<R>, lang: &str) {
    use tauri::Manager;
    if let Some(state) = app.try_state::<AppState>() {
        state.quit.set_language(lang);
    }
    #[cfg(target_os = "macos")]
    if let Some(item) = app.try_state::<QuitItem<R>>() {
        let _ = item.0.set_text(menu_label(lang));
    }
}

/// Quit, asking first while the setting says so: a native dialog over the
/// window when it shows (a sheet on a Mac), else on its own; *Quit* ends the
/// app (`RunEvent::Exit` keeps the index's progress), *Cancel* leaves it as
/// it was. A request while the dialog is open waits for that answer.
pub fn request<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    use tauri::Manager;
    use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};

    let Some(state) = app.try_state::<AppState>() else {
        app.exit(0);
        return;
    };
    if !state.quit.ask() {
        app.exit(0);
        return;
    }
    if !state.quit.begin() {
        return;
    }
    let w = words(
        &state.quit.language(),
        cfg!(target_os = "macos"),
        busy_sessions(&state).unwrap_or(0),
    );
    let mut dialog = app
        .dialog()
        .message(w.body)
        .title(w.title)
        .kind(MessageDialogKind::Warning)
        .buttons(MessageDialogButtons::OkCancelCustom(w.quit, w.cancel));
    // Over the window when it shows; a minimized or hidden one would hide
    // the question.
    if let Some(window) = app.get_webview_window("main") {
        let shown = window.is_visible().unwrap_or(false) && !window.is_minimized().unwrap_or(false);
        if shown {
            dialog = dialog.parent(&window);
        }
    }
    let handle = app.clone();
    dialog.show(move |quit| {
        if let Some(state) = handle.try_state::<AppState>() {
            state.quit.end();
        }
        if quit {
            tracing::info!("quitting, as asked");
            handle.exit(0);
        }
    });
}

// ─── the routes ──────────────────────────────────────────────────────────────

/// `GET` (anyone signed in) and `PUT` (the desktop only) `/api/app/quit`.
pub fn api_router() -> Router<AppState> {
    Router::new().route("/app/quit", get(get_quit).put(put_quit))
}

fn view(state: &AppState) -> Value {
    json!({ "ask": state.quit.ask() })
}

async fn get_quit(Authed(_): Authed, State(state): State<AppState>) -> Json<Value> {
    Json(view(&state))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Switch {
    ask: bool,
}

async fn put_quit(
    DesktopOnly(ctx): DesktopOnly,
    State(state): State<AppState>,
    Body(req): Body<Switch>,
) -> ApiResult<Json<Value>> {
    state
        .quit
        .set_ask(req.ask)
        .map_err(|e| ApiError::internal(format!("The setting could not be saved: {e}")))?;
    state.devices.audit.record(AuditEntry {
        detail: Some(json!({ "ask": req.ask })),
        ..AuditEntry::from_ctx(&ctx, "app.quit_confirm")
    });
    Ok(Json(view(&state)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_asks_by_default_and_keeps_the_choice() {
        let dir = tempfile::tempdir().unwrap();
        let q = QuitGuard::load(Some(dir.path()));
        assert!(q.ask(), "on by default");
        q.set_ask(false).unwrap();
        assert!(!QuitGuard::load(Some(dir.path())).ask(), "kept");
        // A file this build can't read: on.
        std::fs::write(dir.path().join(FILE), "{\"ask\": \"maybe\"}").unwrap();
        assert!(QuitGuard::load(Some(dir.path())).ask());
        std::fs::write(dir.path().join(FILE), "not json").unwrap();
        assert!(QuitGuard::load(Some(dir.path())).ask());
    }

    #[test]
    fn one_dialog_at_a_time() {
        let q = QuitGuard::load(None);
        assert!(q.begin());
        assert!(!q.begin(), "the second request waits for the first answer");
        q.end();
        assert!(q.begin());
    }

    #[test]
    fn the_dialog_speaks_the_windows_language_and_counts_the_busy_sessions() {
        let en = words("en", true, 0);
        assert_eq!(en.title, "Quit Mother Claude?");
        assert!(en.body.contains("this Mac,"));
        assert!(!en.body.contains("busy"));
        assert_eq!((en.quit.as_str(), en.cancel.as_str()), ("Quit", "Cancel"));
        assert!(words("en", false, 1)
            .body
            .contains("this PC, and the sessions Mother Claude started can't take messages until you open it again. 1 session Mother Claude started is busy right now."));
        assert!(words("en", true, 3).body.contains("3 sessions"));
        let vi = words("vi", true, 2);
        assert_eq!(vi.title, "Thoát Mother Claude?");
        assert!(vi.body.contains("máy Mac này") && vi.body.contains("2 phiên"));
        assert_eq!((vi.quit.as_str(), vi.cancel.as_str()), ("Thoát", "Hủy"));
        // A language it does not speak: English.
        assert_eq!(words("fr", true, 0), en);
        assert_eq!(menu_label("vi"), "Thoát Mother Claude");
        assert_eq!(menu_label("de"), "Quit Mother Claude");
        let q = QuitGuard::load(None);
        assert_eq!(q.language(), "en");
        q.set_language("vi");
        assert_eq!(q.language(), "vi");
    }
}
