//! A repository: the folder that scopes and files are named from.

use std::path::{Component, Path, PathBuf};

use crate::entry::{Scope, ScopeError};

/// A repository, known by its root folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repository {
    root: PathBuf,
}

impl Repository {
    /// Name of the entry that the root folder of a Git repository has.
    pub const GIT_ENTRY: &'static str = ".git";

    /// Describes the repository with the root `root`.
    pub fn new(root: &Path) -> Self {
        Self {
            root: normalize(root),
        }
    }

    /// Returns the repository that `folder` is in. Its root is the nearest
    /// folder, from `folder` upwards, for which `is_root` is true.
    ///
    /// If there is none, the root is the root of the file system: files and
    /// scopes are then named by their full paths, so that every agent names
    /// a file in the same way.
    pub fn containing(folder: &Path, is_root: impl Fn(&Path) -> bool) -> Self {
        let folder = normalize(folder);
        let root = folder
            .ancestors()
            .find(|&ancestor| is_root(ancestor))
            .or_else(|| folder.ancestors().last())
            .unwrap_or(folder.as_path());
        Self {
            root: root.to_path_buf(),
        }
    }

    /// Returns the root folder.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Returns `path` as a file of the repository. Returns `None` if the path
    /// is not below the root, or is not valid UTF-8.
    pub fn file(&self, path: &Path) -> Option<RepoFile> {
        let path = normalize(path);
        let full = path.to_str()?;
        let name = path.strip_prefix(&self.root).ok()?.to_str()?;
        (!name.is_empty()).then(|| RepoFile {
            name: name.to_owned(),
            full: full.to_owned(),
        })
    }

    /// Returns the scope for `patterns`, which an agent typed in the folder
    /// `cwd`. Each path is taken from `cwd` and named from the root, and the
    /// scope has the root. The pattern `*` alone stays the whole bucket.
    ///
    /// # Errors
    ///
    /// Returns [`ScopeError::OutsideRoot`] if a pattern names a path outside
    /// the root, [`ScopeError::NotUtf8`] if the root or a pattern is not
    /// valid UTF-8, and the errors of [`Scope::new`].
    ///
    /// # Examples
    ///
    /// ```
    /// use std::path::Path;
    ///
    /// use conductor_core::entry::ScopeError;
    /// use conductor_core::repository::Repository;
    ///
    /// let repository = Repository::new(Path::new("/repo"));
    /// let scope = repository.scope(["lex.rs", "../docs/*"], Path::new("/repo/src/parser"))?;
    /// assert_eq!(scope.patterns(), ["src/parser/lex.rs", "src/docs/*"]);
    /// # Ok::<(), ScopeError>(())
    /// ```
    pub fn scope<I>(&self, patterns: I, cwd: &Path) -> Result<Scope, ScopeError>
    where
        I: IntoIterator,
        I::Item: AsRef<str>,
    {
        let patterns = patterns
            .into_iter()
            .map(|pattern| {
                let pattern = pattern.as_ref().trim();
                // `*` is no path, and `Scope::new` refuses an empty pattern.
                if pattern.is_empty() || pattern == Scope::WHOLE_BUCKET {
                    return Ok(pattern.to_owned());
                }
                let path = normalize(&cwd.join(pattern));
                let relative = path
                    .strip_prefix(&self.root)
                    .map_err(|_| ScopeError::OutsideRoot)?;
                match relative.to_str() {
                    // The root itself: everything in the repository.
                    Some("") => Ok(Scope::WHOLE_BUCKET.to_owned()),
                    Some(relative) => Ok(relative.to_owned()),
                    None => Err(ScopeError::NotUtf8),
                }
            })
            .collect::<Result<Vec<String>, ScopeError>>()?;
        let root = self.root.to_str().ok_or(ScopeError::NotUtf8)?;
        Ok(Scope::new(patterns)?.with_root(root))
    }
}

/// A file of a repository. [`Repository::file`] makes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoFile {
    name: String,
    full: String,
}

impl RepoFile {
    /// Returns the path of the file from the root of its repository, as a
    /// scope names it: `src/parser/lex.rs`.
    pub fn as_str(&self) -> &str {
        &self.name
    }

    /// Returns the full path of the file: `/home/me/repo/src/parser/lex.rs`.
    pub fn full_path(&self) -> &str {
        &self.full
    }
}

/// Returns `path` without its `.` parts, and with each `..` part resolved
/// against the part before it. A `..` part with no part before it stays at
/// the root in an absolute path, and is kept in a relative path. Only the
/// names are looked at: the file system is not asked, so a link is not
/// followed.
///
/// # Examples
///
/// ```
/// use std::path::Path;
///
/// use conductor_core::repository::normalize;
///
/// assert_eq!(
///     normalize(Path::new("/repo/src/./parser/../lex.rs")),
///     Path::new("/repo/src/lex.rs")
/// );
/// assert_eq!(normalize(Path::new("../a/./b.md")), Path::new("../a/b.md"));
/// ```
pub fn normalize(path: &Path) -> PathBuf {
    let mut normal = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => match normal.components().next_back() {
                Some(Component::Normal(_)) => {
                    normal.pop();
                }
                // `..` at the root stays at the root.
                Some(Component::RootDir | Component::Prefix(_)) => {}
                // Nothing to resolve it against: the path leads out of the
                // folder that it is relative to.
                _ => normal.push(part),
            },
            part => normal.push(part),
        }
    }
    normal
}
