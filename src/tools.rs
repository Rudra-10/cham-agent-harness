use std::io;
use std::path::{Component, Path, PathBuf};
use std::io::Read;

const MAX_FILE_BYTES: usize = 16 * 1024;

pub(super) fn resolve_workspace_file(root: &Path, requested: &Path) -> io::Result<PathBuf> {
    if requested.as_os_str().is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "requested file path is empty",
        ));
    }

    if requested.components().any(|component| {
        matches!(
            component,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        )
    }) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "requested file path must be relative and must not contain '..'",
        ));
    }

    let resolved_root = root.canonicalize()?;
    let resolved_file = resolved_root.join(requested).canonicalize()?;

    if !resolved_file.starts_with(&resolved_root) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "requested file resolves outside the workspace",
        ));
    }

    if !resolved_file.metadata()?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "requested path is not a regular file",
        ));
    }

    Ok(resolved_file)
}

pub(super) fn read_workspace_file(root: &Path, requested: &Path) -> io::Result<String>
{

    let path = resolve_workspace_file(root, requested)?;
    let file = std::fs::File::open(path)?;
    let mut bytes = Vec::new();

    file.take((MAX_FILE_BYTES + 1) as u64)
    .read_to_end(&mut bytes)?;

    if bytes.len() > MAX_FILE_BYTES {
        return Err(io::Error::new(
        io::ErrorKind::InvalidData,
        "file exceeds the 16 KiB limit",
        ));
    }

    String::from_utf8(bytes).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))

}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_a_workspace_file() -> io::Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let requested = Path::new("src/main.rs");

        let resolved = resolve_workspace_file(root, requested)?;

        assert_eq!(resolved, root.join(requested).canonicalize()?);
        Ok(())
    }

    #[test]
    fn rejects_invalid_paths_and_directories() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        for requested in ["", "../notes.txt", "/notes.txt", "src"] {
            let error = resolve_workspace_file(root, Path::new(requested)).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{requested:?}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn rejects_a_windows_drive_prefix() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let error = resolve_workspace_file(root, Path::new("C:notes.txt")).unwrap_err();

        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    }

    #[test]
    fn reports_a_missing_file() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let error =
            resolve_workspace_file(root, Path::new("src/missing-resolver-test.txt")).unwrap_err();

        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }
}
