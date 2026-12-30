use std::fmt;
use std::fs;
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone)]
pub struct PathError {
    pub code: &'static str,
    pub message: String,
}

impl fmt::Display for PathError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for PathError {}

/// Rejects `..` components and any symlink along existing ancestors or target itself.
pub fn validate_no_symlink_or_traversal(path: &Path) -> Result<(), PathError> {
    if path.as_os_str().is_empty() {
        return Err(PathError {
            code: "INVALID_PATH",
            message: "path is empty".into(),
        });
    }
    for comp in path.components() {
        if matches!(comp, Component::ParentDir) {
            return Err(PathError {
                code: "SYMLINK_ESCAPE",
                message: format!("path traversal '..' is forbidden: {}", path.display()),
            });
        }
    }
    let mut cur = PathBuf::new();
    for comp in path.components() {
        cur.push(comp);
        // Allow macOS top-level OS aliases (/tmp -> /private/tmp, /var -> /private/var, /etc -> /private/etc)
        // when they are not the final target path itself.
        #[cfg(target_os = "macos")]
        {
            if cur != path
                && matches!(cur.to_str(), Some("/tmp" | "/var" | "/etc"))
            {
                continue;
            }
        }
        match fs::symlink_metadata(&cur) {
            Ok(meta) => {
                if meta.file_type().is_symlink() {
                    return Err(PathError {
                        code: "SYMLINK_ESCAPE",
                        message: format!("symlink component is forbidden: {}", cur.display()),
                    });
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => break,
            Err(_) => break,
        }
    }
    Ok(())
}

/// Resolves a relative or absolute candidate path strictly inside `root`, rejecting
/// `..` traversal, symlinks, and escapes outside `root`.
pub fn resolve_under_root(root: &Path, candidate: &str) -> Result<PathBuf, PathError> {
    if candidate.is_empty() {
        return Err(PathError {
            code: "INVALID_PATH",
            message: "path is empty".into(),
        });
    }
    if candidate.contains('\0') {
        return Err(PathError {
            code: "INVALID_PATH",
            message: "NUL byte in path is forbidden".into(),
        });
    }
    let cand = Path::new(candidate);
    for comp in cand.components() {
        if matches!(comp, Component::ParentDir) {
            return Err(PathError {
                code: "SYMLINK_ESCAPE",
                message: format!("path traversal '..' is forbidden: {}", candidate),
            });
        }
    }

    let root_canon = fs::canonicalize(root).map_err(|e| PathError {
        code: "INVALID_ROOT",
        message: format!("cannot resolve root '{}': {}", root.display(), e),
    })?;

    let joined = if cand.is_absolute() {
        cand.to_path_buf()
    } else {
        root_canon.join(cand)
    };

    // Check relative segments for symlinks (allow OS root symlinks like /var -> /private/var)
    let rel = joined.strip_prefix(&root_canon).map_err(|_| PathError {
        code: "SYMLINK_ESCAPE",
        message: format!("path escapes root '{}': {}", root.display(), candidate),
    })?;

    let mut cur = root_canon.clone();
    for comp in rel.components() {
        cur.push(comp);
        if let Ok(meta) = fs::symlink_metadata(&cur) {
            if meta.file_type().is_symlink() {
                return Err(PathError {
                    code: "SYMLINK_ESCAPE",
                    message: format!("symlink is forbidden inside root: {}", cur.display()),
                });
            }
        }
    }

    // If path exists, double-check canonicalized path stays inside root_canon.
    if joined.exists() {
        let joined_canon = fs::canonicalize(&joined).map_err(|e| PathError {
            code: "SYMLINK_ESCAPE",
            message: format!("cannot resolve '{}': {}", joined.display(), e),
        })?;
        if !joined_canon.starts_with(&root_canon) {
            return Err(PathError {
                code: "SYMLINK_ESCAPE",
                message: format!("resolved path escapes root: {}", candidate),
            });
        }
        return Ok(joined_canon);
    }

    Ok(joined)
}

/// Validates an output file path directly for CLI (no symlink at target or parent components,
/// and no `..` traversal).
pub fn ensure_safe_dir(path: &Path) -> Result<(), PathError> {
    validate_no_symlink_or_traversal(path)?;
    if path.exists() {
        let meta = fs::symlink_metadata(path).map_err(|e| PathError {
            code: "IO_ERROR",
            message: format!("cannot stat '{}': {}", path.display(), e),
        })?;
        if meta.file_type().is_symlink() {
            return Err(PathError {
                code: "SYMLINK_ESCAPE",
                message: format!("output directory is a symlink: {}", path.display()),
            });
        }
        if !meta.is_dir() {
            return Err(PathError {
                code: "INVALID_PATH",
                message: format!("output path is not a directory: {}", path.display()),
            });
        }
    } else {
        fs::create_dir_all(path).map_err(|e| PathError {
            code: "IO_ERROR",
            message: format!("cannot create directory '{}': {}", path.display(), e),
        })?;
    }
    Ok(())
}

/// Validates that a single relative filename inside `dir` (and optionally contained in `root`)
/// is NOT a symlink, contains no separators or `..`, exists as a regular file, and stays strictly
/// inside `dir` (and `root` if provided).
pub fn validate_read_file_in_dir(
    dir: &Path,
    filename: &str,
    root: Option<&Path>,
) -> Result<PathBuf, PathError> {
    if filename.is_empty()
        || filename.contains('/')
        || filename.contains('\\')
        || filename.contains("..")
        || filename.contains('\0')
    {
        return Err(PathError {
            code: "SYMLINK_ESCAPE",
            message: format!("unsafe filename '{}'", filename),
        });
    }
    validate_no_symlink_or_traversal(dir)?;
    let dir_canon = fs::canonicalize(dir).map_err(|e| PathError {
        code: "IO_ERROR",
        message: format!("cannot resolve directory '{}': {}", dir.display(), e),
    })?;
    if let Some(r) = root {
        let root_canon = fs::canonicalize(r).map_err(|e| PathError {
            code: "INVALID_ROOT",
            message: format!("cannot resolve root '{}': {}", r.display(), e),
        })?;
        if !dir_canon.starts_with(&root_canon) {
            return Err(PathError {
                code: "SYMLINK_ESCAPE",
                message: format!("directory escapes root '{}': {}", r.display(), dir.display()),
            });
        }
    }
    let full = dir_canon.join(filename);
    let meta = fs::symlink_metadata(&full).map_err(|e| PathError {
        code: "IO_ERROR",
        message: format!("cannot stat '{}': {}", full.display(), e),
    })?;
    if meta.file_type().is_symlink() {
        return Err(PathError {
            code: "SYMLINK_ESCAPE",
            message: format!("symlink file is forbidden: {}", full.display()),
        });
    }
    if !meta.is_file() {
        return Err(PathError {
            code: "INVALID_PATH",
            message: format!("path is not a regular file: {}", full.display()),
        });
    }
    let file_canon = fs::canonicalize(&full).map_err(|e| PathError {
        code: "SYMLINK_ESCAPE",
        message: format!("cannot resolve file '{}': {}", full.display(), e),
    })?;
    if !file_canon.starts_with(&dir_canon) {
        return Err(PathError {
            code: "SYMLINK_ESCAPE",
            message: format!("file escapes directory '{}': {}", dir.display(), filename),
        });
    }
    if let Some(r) = root {
        let root_canon = fs::canonicalize(r).map_err(|e| PathError {
            code: "INVALID_ROOT",
            message: format!("cannot resolve root '{}': {}", r.display(), e),
        })?;
        if !file_canon.starts_with(&root_canon) {
            return Err(PathError {
                code: "SYMLINK_ESCAPE",
                message: format!("file escapes root '{}': {}", r.display(), filename),
            });
        }
    }
    Ok(file_canon)
}

/// Validates a single output file name (no separators, no `..`, no symlinks).
pub fn safe_write_file(dir: &Path, filename: &str, data: &[u8]) -> Result<PathBuf, PathError> {
    if filename.is_empty()
        || filename.contains('/')
        || filename.contains('\\')
        || filename.contains("..")
    {
        return Err(PathError {
            code: "INVALID_PATH",
            message: format!("unsafe output filename: {}", filename),
        });
    }
    let full = dir.join(filename);
    if let Ok(meta) = fs::symlink_metadata(&full) {
        if meta.file_type().is_symlink() {
            return Err(PathError {
                code: "SYMLINK_ESCAPE",
                message: format!("refusing to overwrite symlink: {}", full.display()),
            });
        }
    }
    fs::write(&full, data).map_err(|e| PathError {
        code: "IO_ERROR",
        message: format!("cannot write '{}': {}", full.display(), e),
    })?;
    Ok(full)
}
