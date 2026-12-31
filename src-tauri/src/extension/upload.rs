//! `browser_upload`: which files the desktop reads for the extension (the
//! extension never reads the disk).
//!
//! A file may come only from the calling session's project folder (its cwd)
//! or a folder the user approved for uploads (Browser › Options),
//! resolved with symlinks followed. Never from any account's config directory, Mother
//! Claude's own data, `~/.ssh`, shell startup files, `.claude/`, `.mcp.json`
//! or git hooks (`pending::sensitive_path`), and never a file that usually
//! holds secrets (`.env`, keys, `.npmrc`, `.netrc`, …): the user uploads
//! those by hand. At most [`MAX_FILES`] files.
//!
//! Two ways to the page ([`Mode`]): up to [`MAX_BYTES`] in all the desktop
//! reads the files and sends their bytes, so the `upload` frame stays under
//! the 8 MiB frame limit; a larger upload (each file up to
//! [`MAX_PATH_FILE_BYTES`]) sends only the files' paths, and Chrome reads
//! them from the disk itself when the page uploads them (the extension's
//! `DOM.setFileInputFiles`, which needs Chrome's "Allow access to file URLs"
//! for the extension). Nothing passes through a model either way.

use std::path::{Path, PathBuf};

use base64::Engine as _;
use serde_json::{json, Value};

use crate::mcp::ToolError;
use crate::state::AppState;

/// Files in one upload.
pub const MAX_FILES: usize = 10;
/// Bytes an upload carries in its frame (base64 makes it about 6.7 MiB on
/// the wire); above it the files go by path.
pub const MAX_BYTES: u64 = 5 * 1024 * 1024;
/// The largest file an upload by path takes.
pub const MAX_PATH_FILE_BYTES: u64 = 4 * 1024 * 1024 * 1024;

/// How the files reach the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Their bytes, in the `upload` frame.
    Bytes,
    /// Their paths: Chrome reads them itself (extension 0.1.5+).
    Paths,
}

/// Bytes for an upload that fits in a frame, paths for a larger one.
pub fn mode(files: &[UploadFile]) -> Mode {
    if files.iter().map(|f| f.size).sum::<u64>() <= MAX_BYTES {
        Mode::Bytes
    } else {
        Mode::Paths
    }
}

/// "1.4 GB", "332 KB": a size for an approval card, as the dashboard writes
/// sizes (`fileSize`: powers of 1024).
pub fn size_label(bytes: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = 1024 * KB;
    const GB: u64 = 1024 * MB;
    match bytes {
        b if b < KB => format!("{b} bytes"),
        b if b < MB => format!("{} KB", (b as f64 / KB as f64).round()),
        b if b < GB => format!("{:.1} MB", b as f64 / MB as f64),
        b => format!("{:.1} GB", b as f64 / GB as f64),
    }
}

/// A file that passed the checks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UploadFile {
    /// Resolved: no symlink anywhere in it when it was checked.
    pub path: PathBuf,
    pub name: String,
    pub size: u64,
    pub mime: &'static str,
    /// The file it was (device, inode) when checked, where the system says.
    identity: Option<(u64, u64)>,
}

/// A file's (device, inode), where the system has them.
#[cfg(unix)]
fn identity(meta: &std::fs::Metadata) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    Some((meta.dev(), meta.ino()))
}

#[cfg(not(unix))]
fn identity(_meta: &std::fs::Metadata) -> Option<(u64, u64)> {
    None
}

/// File names that usually hold secrets (a task's deliverables are never
/// shown either: `orchestration::deliverables`).
pub(crate) fn secret_file(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n == ".env"
        || n.starts_with(".env.")
        || n.ends_with(".env")
        || n.starts_with("id_rsa")
        || n.starts_with("id_ed25519")
        || n.starts_with("id_ecdsa")
        || n.starts_with("id_dsa")
        || [
            ".pem",
            ".key",
            ".p12",
            ".pfx",
            ".keystore",
            ".jks",
            ".kdbx",
            ".asc",
            ".gpg",
        ]
        .iter()
        .any(|ext| n.ends_with(ext))
        || [
            ".npmrc",
            ".pypirc",
            ".netrc",
            "_netrc",
            ".pgpass",
            ".git-credentials",
            ".dockercfg",
            "credentials",
            "credentials.json",
            "secrets.json",
            "secrets.yaml",
            "secrets.yml",
            "service-account.json",
            "known_hosts",
            "authorized_keys",
        ]
        .contains(&n.as_str())
}

/// A MIME type from the extension.
pub fn mime_for(name: &str) -> &'static str {
    let ext = name
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "pdf" => "application/pdf",
        "txt" | "log" => "text/plain",
        "md" => "text/markdown",
        "csv" => "text/csv",
        "json" => "application/json",
        "html" | "htm" => "text/html",
        "xml" => "application/xml",
        "zip" => "application/zip",
        "gz" | "tgz" => "application/gzip",
        "mp4" => "video/mp4",
        "mp3" => "audio/mpeg",
        "doc" => "application/msword",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xls" => "application/vnd.ms-excel",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        _ => "application/octet-stream",
    }
}

fn refuse(message: impl Into<String>) -> ToolError {
    ToolError::new("upload_refused", message)
}

/// `p` resolved (symlinks followed), when it exists.
pub(crate) fn canonical(p: &Path) -> Option<PathBuf> {
    dunce::canonicalize(p).ok()
}

/// Where uploads may come from: the session's project and the approved
/// folders, resolved.
fn roots(cwd: Option<&str>, folders: &[String]) -> Vec<PathBuf> {
    cwd.filter(|c| !c.trim().is_empty())
        .map(PathBuf::from)
        .into_iter()
        .chain(folders.iter().map(PathBuf::from))
        .filter(|p| p.is_absolute())
        .filter_map(|p| canonical(&p))
        .collect()
}

/// Every account's config directory (and the Default's `~/.claude.json`)
/// and Mother Claude's data folder, as given and resolved.
pub(crate) fn config_dirs(state: &AppState) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = state
        .accounts
        .homes()
        .into_iter()
        .map(|(_, h)| h.base().to_path_buf())
        .chain(std::iter::once(state.home.base().to_path_buf()))
        .flat_map(|p| {
            let c = canonical(&p);
            std::iter::once(p).chain(c)
        })
        .collect();
    out.extend(crate::persist::app_data_dir());
    out
}

/// The folders below `dirs`, which are Mother Claude's and Claude Code's own, that
/// are none of that but the project `cwd` works in: the code of a task or a role
/// another computer sent here (`machines::work::project_folder`).
fn own_work(dirs: &[PathBuf], cwd: Option<&str>) -> Vec<PathBuf> {
    let Some(cwd) = cwd.filter(|c| !c.is_empty()).map(PathBuf::from) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for at in std::iter::once(cwd.clone()).chain(canonical(&cwd)) {
        let of = |d: &PathBuf| crate::machines::work::project_folder(d, &at);
        out.extend(dirs.iter().filter_map(of).filter_map(|p| canonical(&p)));
    }
    out
}

/// Check the paths a model asked to upload.
pub fn check(
    state: &AppState,
    cwd: Option<&str>,
    paths: &[String],
) -> Result<Vec<UploadFile>, ToolError> {
    if paths.is_empty() {
        return Err(ToolError::invalid("Give at least one file in `paths`."));
    }
    if paths.len() > MAX_FILES {
        return Err(ToolError::invalid(format!(
            "At most {MAX_FILES} files in one upload."
        )));
    }
    let folders = state.extension.settings.get().upload_folders;
    let allowed = roots(cwd, &folders);
    if allowed.is_empty() {
        return Err(refuse(
            "Mother Claude does not know this session's project folder, and no upload folder \
             is approved: the user can approve one in Mother Claude (Browser › \
             Settings).",
        ));
    }
    let forbidden = config_dirs(state);
    let own = own_work(&forbidden, cwd);
    let env = crate::pending::DangerEnv::current(cwd);
    let mut out = Vec::new();
    for raw in paths {
        let raw = raw.trim();
        let given = if let Some(rest) = raw.strip_prefix("~/") {
            crate::claude::user_home_dir()
                .map(|h| h.join(rest))
                .ok_or_else(|| refuse("No home folder to resolve ~ against."))?
        } else {
            PathBuf::from(raw)
        };
        let given = if given.is_absolute() {
            given
        } else {
            match cwd {
                Some(c) if !c.is_empty() => Path::new(c).join(given),
                _ => {
                    return Err(ToolError::invalid(format!(
                        "{raw} is relative and the session's folder is unknown: give a full \
                         path."
                    )))
                }
            }
        };
        let Some(path) = canonical(&given) else {
            return Err(ToolError::new(
                "not_found",
                format!("{raw} does not exist."),
            ));
        };
        let meta = std::fs::metadata(&path)
            .map_err(|e| ToolError::new("not_found", format!("{raw} cannot be read: {e}.")))?;
        if !meta.is_file() {
            return Err(ToolError::invalid(format!("{raw} is not a file.")));
        }
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let within = |dirs: &[PathBuf]| dirs.iter().any(|d| path.starts_with(d));
        if within(&forbidden) && !within(&own) {
            return Err(refuse(format!(
                "{raw} is in a Claude Code configuration folder or Mother Claude's own data: \
                 never uploaded."
            )));
        }
        if let Some(why) = crate::pending::sensitive_path(&path.to_string_lossy(), &env) {
            return Err(refuse(format!("{raw} is {why}: never uploaded.")));
        }
        if secret_file(&name) {
            return Err(refuse(format!(
                "{name} usually holds secrets: Mother Claude never uploads it for a model. The \
                 user can upload it by hand."
            )));
        }
        if !allowed.iter().any(|r| path.starts_with(r)) {
            return Err(refuse(format!(
                "{raw} is outside this session's project folder and the approved upload \
                 folders (Mother Claude › Browser › Options)."
            )));
        }
        if meta.len() > MAX_PATH_FILE_BYTES {
            return Err(refuse(format!(
                "{name} is larger than {} GiB, the most one file uploads.",
                MAX_PATH_FILE_BYTES / (1024 * 1024 * 1024)
            )));
        }
        out.push(UploadFile {
            mime: mime_for(&name),
            name,
            size: meta.len(),
            identity: identity(&meta),
            path,
        });
    }
    Ok(out)
}

fn changed(f: &UploadFile) -> ToolError {
    refuse(format!(
        "{} changed after it was approved: not uploaded.",
        f.name
    ))
}

/// `f` opened again after the approval, when it is still the file that was
/// checked and approved: the same resolved path (no symlink swapped in
/// since) and, where the system tells, the same file.
fn reopen(f: &UploadFile) -> Result<(std::fs::File, std::fs::Metadata), ToolError> {
    if canonical(&f.path).as_deref() != Some(f.path.as_path()) {
        return Err(changed(f));
    }
    let file = std::fs::File::open(&f.path)
        .map_err(|e| ToolError::new("not_found", format!("{} cannot be read: {e}.", f.name)))?;
    let meta = file.metadata().map_err(|_| changed(f))?;
    if !meta.is_file() || identity(&meta) != f.identity {
        return Err(changed(f));
    }
    Ok((file, meta))
}

/// The `paths` of an `upload` command by path ([`Mode::Paths`], after the
/// approval): each file checked again as [`read`] does, then only its path,
/// name, type and size. Chrome opens it when the page uploads it.
pub fn paths(files: &[UploadFile]) -> Result<Vec<Value>, ToolError> {
    files
        .iter()
        .map(|f| {
            let (_, meta) = reopen(f)?;
            if meta.len() > MAX_PATH_FILE_BYTES {
                return Err(refuse(format!("{} grew too large to upload.", f.name)));
            }
            Ok(json!({
                "path": f.path.to_string_lossy(),
                "name": f.name,
                "mimeType": f.mime,
                "size": meta.len(),
            }))
        })
        .collect()
}

/// The `files` of an `upload` command (read after the approval). Each must
/// still be the file that was checked and approved: the same resolved path
/// (no symlink swapped in since) and, where the system tells, the same file.
pub fn read(files: &[UploadFile]) -> Result<Vec<Value>, ToolError> {
    use std::io::Read as _;
    files
        .iter()
        .map(|f| {
            let (file, _) = reopen(f)?;
            let mut bytes = Vec::new();
            file.take(MAX_BYTES + 1)
                .read_to_end(&mut bytes)
                .map_err(|e| {
                    ToolError::new("not_found", format!("{} cannot be read: {e}.", f.name))
                })?;
            if bytes.len() as u64 > MAX_BYTES {
                return Err(refuse(format!("{} grew too large to upload.", f.name)));
            }
            Ok(json!({
                "name": f.name,
                "mimeType": f.mime,
                "data": base64::engine::general_purpose::STANDARD.encode(bytes),
            }))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> AppState {
        crate::state::Inner::new(
            crate::claude::ClaudeHome::with_base(std::env::temp_dir().join("mc-no-such-home")),
            crate::state::ServerConfig {
                host: "127.0.0.1".into(),
                port: 0,
            },
            crate::server::auth::Auth::ephemeral(),
        )
    }

    #[test]
    fn only_project_files_that_are_not_secrets() {
        let st = state();
        let project = tempfile::tempdir().unwrap();
        let p = project.path();
        std::fs::write(p.join("report.pdf"), b"%PDF").unwrap();
        std::fs::write(p.join(".env"), b"KEY=1").unwrap();
        std::fs::create_dir_all(p.join(".claude")).unwrap();
        std::fs::write(p.join(".claude/settings.json"), b"{}").unwrap();
        std::fs::create_dir_all(p.join("sub")).unwrap();
        let cwd = p.to_string_lossy().into_owned();

        let ok = check(&st, Some(&cwd), &["report.pdf".into()]).unwrap();
        assert_eq!(ok.len(), 1);
        assert_eq!(ok[0].name, "report.pdf");
        assert_eq!(ok[0].mime, "application/pdf");
        let files = read(&ok).unwrap();
        assert_eq!(files[0]["data"], "JVBERg==");
        // Swapped for a link to something else after the approval: refused.
        #[cfg(unix)]
        {
            // (The original stays alive under another name, so no new file
            // can reuse its inode.)
            std::fs::write(p.join("secret.txt"), b"x").unwrap();
            std::fs::rename(p.join("report.pdf"), p.join("orig.pdf")).unwrap();
            std::os::unix::fs::symlink(p.join("secret.txt"), p.join("report.pdf")).unwrap();
            assert_eq!(read(&ok).unwrap_err().code, "upload_refused");
            // Replaced by another file of the same name: refused too.
            std::fs::write(p.join("new.pdf"), b"%PDF").unwrap();
            std::fs::rename(p.join("new.pdf"), p.join("report.pdf")).unwrap();
            assert_eq!(read(&ok).unwrap_err().code, "upload_refused");
        }

        let code = |paths: &[&str]| {
            check(
                &st,
                Some(&cwd),
                &paths.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
            )
            .unwrap_err()
            .code
        };
        assert_eq!(code(&[".env"]), "upload_refused");
        assert_eq!(code(&[".claude/settings.json"]), "upload_refused");
        assert_eq!(code(&["sub"]), "invalid_arguments");
        assert_eq!(code(&["missing.txt"]), "not_found");
        assert_eq!(code(&[]), "invalid_arguments");

        // Outside the project: refused, unless the folder is approved.
        let other = tempfile::tempdir().unwrap();
        std::fs::write(other.path().join("a.png"), b"png").unwrap();
        let outside = other.path().join("a.png").to_string_lossy().into_owned();
        assert_eq!(code(&[&outside]), "upload_refused");
        st.extension
            .settings
            .update(|s| {
                s.upload_folders
                    .push(other.path().to_string_lossy().into_owned());
                Ok(())
            })
            .unwrap();
        assert!(check(&st, Some(&cwd), &[outside]).is_ok());

        // No project and no folder: nothing.
        let st2 = state();
        assert_eq!(
            check(&st2, None, &["/tmp/x".into()]).unwrap_err().code,
            "upload_refused"
        );
    }

    #[test]
    fn secret_names_and_mime_types() {
        for n in [
            ".env",
            ".env.local",
            "prod.env",
            "id_rsa",
            "id_ed25519.pub",
            "cert.pem",
            ".npmrc",
        ] {
            assert!(secret_file(n), "{n}");
        }
        for n in ["report.pdf", "env.md", "keyboard.png", "README"] {
            assert!(!secret_file(n), "{n}");
        }
        assert_eq!(mime_for("a.PNG"), "image/png");
        assert_eq!(mime_for("noext"), "application/octet-stream");
    }

    /// The project of a role another computer sent here lies among our data, and
    /// is none of it.
    #[test]
    fn a_roles_own_project_is_not_mother_claudes_data() {
        let dir = tempfile::tempdir().unwrap();
        let data = canonical(dir.path()).unwrap();
        let work = data.join("machines/work");
        let project = work.join("roles/rb_0123456789abcdef/shop");
        std::fs::create_dir_all(project.join("art")).unwrap();
        let dirs = [data.clone(), PathBuf::from("/Users/me/.claude")];
        let own = |cwd: &Path| own_work(&dirs, Some(&cwd.to_string_lossy()));
        assert!(own(&project).contains(&project));
        assert!(own(&project.join("art")).contains(&project));
        // Its record beside it, another folder of ours, a project elsewhere.
        for other in [work.join("roles"), work.join("runs"), data, "/tmp".into()] {
            assert_eq!(own(&other), Vec::<PathBuf>::new(), "{other:?}");
        }
        assert_eq!(own_work(&dirs, None), Vec::<PathBuf>::new());
    }

    #[test]
    fn a_large_upload_goes_by_path_and_checks_the_file_again() {
        let st = state();
        let project = tempfile::tempdir().unwrap();
        let p = project.path();
        let cwd = p.to_string_lossy().into_owned();
        std::fs::write(p.join("small.txt"), b"hello").unwrap();
        // Sparse: 6 MiB on paper, nothing on the disk.
        let big = std::fs::File::create(p.join("part-1.mp4")).unwrap();
        big.set_len(MAX_BYTES + 1024 * 1024).unwrap();
        drop(big);

        let small = check(&st, Some(&cwd), &["small.txt".into()]).unwrap();
        assert_eq!(mode(&small), Mode::Bytes);
        let large = check(&st, Some(&cwd), &["part-1.mp4".into()]).unwrap();
        assert_eq!(mode(&large), Mode::Paths);
        // Together they go by path too.
        let both = check(&st, Some(&cwd), &["small.txt".into(), "part-1.mp4".into()]).unwrap();
        assert_eq!(mode(&both), Mode::Paths);

        let sent = paths(&large).unwrap();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0]["name"], "part-1.mp4");
        assert_eq!(sent[0]["mimeType"], "video/mp4");
        assert_eq!(sent[0]["size"], MAX_BYTES + 1024 * 1024);
        let path = sent[0]["path"].as_str().unwrap();
        assert!(Path::new(path).is_absolute());
        assert!(
            !path.starts_with(r"\\?\"),
            "a plain path for Chrome: {path}"
        );
        assert!(sent[0].get("data").is_none());

        // Gone, or replaced, after the approval: refused.
        std::fs::remove_file(p.join("part-1.mp4")).unwrap();
        assert!(paths(&large).is_err());
    }

    #[test]
    fn sizes_read_as_the_dashboard_writes_them() {
        assert_eq!(size_label(512), "512 bytes");
        assert_eq!(size_label(340 * 1024), "340 KB");
        assert_eq!(size_label(5 * 1024 * 1024), "5.0 MB");
        assert_eq!(size_label(3 * 1024 * 1024 * 1024 / 2), "1.5 GB");
    }
}
