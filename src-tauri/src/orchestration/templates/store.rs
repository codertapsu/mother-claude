//! The templates on disk: the user's own beside the built-in ones.

use super::*;

/// A template as listed: built in or the user's.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    #[serde(flatten)]
    pub template: Template,
    pub builtin: bool,
    /// What validation says now (a file written by an older or newer version
    /// may not pass).
    pub report: Report,
}

/// Why a template could not be saved.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TemplateError {
    #[error("{0}")]
    Invalid(String),
    #[error("The built-in template {0:?} cannot be changed; duplicate it first.")]
    Builtin(String),
    #[error("No template {0:?}.")]
    NotFound(String),
    #[error("A template called {0:?} exists already.")]
    Exists(String),
    #[error("Could not save the template: {0}")]
    Io(String),
}

impl TemplateError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Invalid(_) => "invalid_template",
            Self::Builtin(_) => "builtin_template",
            Self::NotFound(_) => "template_not_found",
            Self::Exists(_) => "template_exists",
            Self::Io(_) => "template_not_saved",
        }
    }
}

/// The user's templates (`<app data dir>/workflows/<id>.json`) and the
/// built-ins.
#[derive(Debug, Default)]
pub struct TemplateStore {
    dir: Option<PathBuf>,
    user: RwLock<BTreeMap<String, Template>>,
}

impl TemplateStore {
    /// Read the user's templates (an unreadable file is skipped and logged).
    /// One whose id a built-in took since it was saved goes on under the
    /// first free `<id>-2`, `<id>-3`…, its file with it.
    pub fn load(data_dir: Option<&Path>) -> Self {
        let dir = data_dir.map(|d| d.join("workflows"));
        let mut user = BTreeMap::new();
        if let Some(dir) = &dir {
            let mut found: Vec<(PathBuf, Template)> = Vec::new();
            if let Ok(entries) = std::fs::read_dir(dir) {
                for e in entries.flatten() {
                    let path = e.path();
                    if path.extension().and_then(|x| x.to_str()) != Some("json") {
                        continue;
                    }
                    let Ok(text) = std::fs::read_to_string(&path) else {
                        continue;
                    };
                    match parse(&text) {
                        Ok(t) if is_id(&t.id, TEMPLATE_ID_MAX) => found.push((path, t)),
                        Ok(_) => {
                            tracing::warn!(path = %path.display(), "template with a bad id ignored")
                        }
                        Err(e) => {
                            tracing::warn!(path = %path.display(), error = %e, "unreadable template ignored")
                        }
                    }
                }
            }
            found.sort_by(|a, b| a.0.cmp(&b.0));
            let (built_in, own): (Vec<_>, Vec<_>) =
                found.into_iter().partition(|(_, t)| is_builtin(&t.id));
            for (_, t) in own {
                user.insert(t.id.clone(), t);
            }
            for (path, mut t) in built_in {
                let id = free_id(&t.id, |id| {
                    is_builtin(id)
                        || user.contains_key(id)
                        || dir.join(format!("{id}.json")).exists()
                });
                tracing::info!(from = %t.id, to = %id, "a template whose id is a built-in's now goes on under another");
                t.id = id;
                match crate::persist::write_json_private(&dir.join(format!("{}.json", t.id)), &t) {
                    Ok(()) => {
                        if let Err(e) = std::fs::remove_file(&path) {
                            tracing::warn!(path = %path.display(), error = %e, "a renamed template's old file stays");
                        }
                    }
                    Err(e) => {
                        tracing::warn!(path = %path.display(), error = %e, "a renamed template is kept in memory only")
                    }
                }
                user.insert(t.id.clone(), t);
            }
        }
        Self {
            dir,
            user: RwLock::new(user),
        }
    }

    fn read(&self) -> std::sync::RwLockReadGuard<'_, BTreeMap<String, Template>> {
        self.user.read().unwrap_or_else(|p| p.into_inner())
    }

    fn write(&self) -> std::sync::RwLockWriteGuard<'_, BTreeMap<String, Template>> {
        self.user.write().unwrap_or_else(|p| p.into_inner())
    }

    /// Every template: the built-ins first, then the user's by name.
    pub fn all(&self) -> Vec<Entry> {
        let mut out: Vec<Entry> = builtins()
            .into_iter()
            .map(|t| Entry {
                report: validate(&t),
                template: t,
                builtin: true,
            })
            .collect();
        let mut user: Vec<Template> = self.read().values().cloned().collect();
        user.sort_by_key(|t| t.name.to_lowercase());
        out.extend(user.into_iter().map(|t| Entry {
            report: validate(&t),
            template: t,
            builtin: false,
        }));
        out
    }

    /// One template and whether it is built in.
    pub fn get(&self, id: &str) -> Option<(Template, bool)> {
        if let Some(t) = builtins().into_iter().find(|t| t.id == id) {
            return Some((t, true));
        }
        self.read().get(id).cloned().map(|t| (t, false))
    }

    /// Create (`create: true`, the id must be free) or replace one of the
    /// user's templates. Validation errors refuse it.
    pub fn save(&self, t: Template, create: bool) -> Result<Template, TemplateError> {
        if is_builtin(&t.id) {
            return Err(TemplateError::Builtin(t.id));
        }
        let report = validate(&t);
        if let Some(e) = report.first_error() {
            return Err(TemplateError::Invalid(e));
        }
        let mut user = self.write();
        if create && user.contains_key(&t.id) {
            return Err(TemplateError::Exists(t.id));
        }
        if !create && !user.contains_key(&t.id) {
            return Err(TemplateError::NotFound(t.id));
        }
        if let Some(dir) = &self.dir {
            crate::persist::write_json_private(&dir.join(format!("{}.json", t.id)), &t)
                .map_err(|e| TemplateError::Io(e.to_string()))?;
        }
        user.insert(t.id.clone(), t.clone());
        Ok(t)
    }

    /// Remove one of the user's templates.
    pub fn remove(&self, id: &str) -> Result<(), TemplateError> {
        if is_builtin(id) {
            return Err(TemplateError::Builtin(id.to_string()));
        }
        let mut user = self.write();
        if user.remove(id).is_none() {
            return Err(TemplateError::NotFound(id.to_string()));
        }
        if let Some(dir) = &self.dir {
            let path = dir.join(format!("{id}.json"));
            if let Err(e) = std::fs::remove_file(&path) {
                if e.kind() != std::io::ErrorKind::NotFound {
                    return Err(TemplateError::Io(e.to_string()));
                }
            }
        }
        Ok(())
    }

    /// A copy of a template under a new id (`<id>-copy`, `-copy-2`, …).
    pub fn duplicate(&self, id: &str, name: Option<&str>) -> Result<Template, TemplateError> {
        let (mut t, _) = self
            .get(id)
            .ok_or_else(|| TemplateError::NotFound(id.to_string()))?;
        let base: String = format!("{}-copy", t.id)
            .chars()
            .take(TEMPLATE_ID_MAX - 3)
            .collect();
        let taken = |c: &str| is_builtin(c) || self.read().contains_key(c);
        let mut candidate = base.clone();
        let mut n = 2;
        while taken(&candidate) {
            candidate = format!("{base}-{n}");
            n += 1;
        }
        t.id = candidate;
        t.name = match name.map(str::trim).filter(|n| !n.is_empty()) {
            Some(n) => n.chars().take(80).collect(),
            None => format!("{} (copy)", t.name).chars().take(80).collect(),
        };
        self.save(t, true)
    }
}
