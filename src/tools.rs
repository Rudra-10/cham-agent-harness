use std::io;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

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

pub(super) fn read_workspace_file(root: &Path, requested: &Path) -> io::Result<String> {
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

    #[test]
    fn reads_file_at_size_limit() -> io::Result<()> {
        let root = std::env::temp_dir().join(format!("cham-read-at-limit-{}", std::process::id()));
        std::fs::create_dir(&root)?;

        let requested = Path::new("sample.txt");
        let contents = "a".repeat(MAX_FILE_BYTES);
        std::fs::write(root.join(requested), &contents)?;

        let result = read_workspace_file(&root, requested);

        std::fs::remove_file(root.join(requested))?;
        std::fs::remove_dir(&root)?;

        assert_eq!(result?, contents);
        Ok(())
    }

    #[test]
    fn reject_file_over_size_limit() -> io::Result<()> {
        let root =
            std::env::temp_dir().join(format!("cham-read-over-limit-{}", std::process::id()));
        std::fs::create_dir(&root)?;

        let requested = Path::new("sample.txt");
        let contents = "a".repeat(MAX_FILE_BYTES + 1);
        std::fs::write(root.join(requested), &contents)?;
        let result = read_workspace_file(&root, requested);

        std::fs::remove_file(root.join(requested))?;
        std::fs::remove_dir(&root)?;

        let error = result.unwrap_err();
        assert!(error.to_string().contains("16 KiB"));
        Ok(())
    }

    #[test]
    fn reject_invalid_utf8() -> io::Result<()> {
        let root =
            std::env::temp_dir().join(format!("cham-read-invalid-utf-{}", std::process::id()));
        std::fs::create_dir(&root)?;

        let requested = Path::new("sample.txt");
        std::fs::write(root.join(requested), [0xFF_u8])?;
        let result = read_workspace_file(&root, requested);

        std::fs::remove_file(root.join(requested))?;
        std::fs::remove_dir(&root)?;

        let error = result.unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        Ok(())
    }

    #[cfg(any(windows, unix))]
    #[test]
    fn rejects_link_pointing_outside_workspace() -> io::Result<()> {
        let fixture =
            std::env::temp_dir().join(format!("cham-read-outside-{}", std::process::id()));
        std::fs::create_dir(&fixture)?;
        let workspace = fixture.join("workspace");
        let outside = fixture.join("outside");
        std::fs::create_dir(&workspace)?;
        std::fs::create_dir(&outside)?;
        let outside_file = outside.join("sample.txt");
        std::fs::write(&outside_file, "outside the workspace")?;
        let link = workspace.join("link");

        #[cfg(windows)]
        {
            let system_root = std::env::var_os("SystemRoot")
                .ok_or_else(|| io::Error::other("SystemRoot is missing"))?;
            // A junction lets this test run without Windows symlink privileges.
            let powershell =
                PathBuf::from(system_root).join("System32/WindowsPowerShell/v1.0/powershell.exe");
            let output = std::process::Command::new(powershell)
                .current_dir(&fixture)
                .args([
                    "-NoProfile",
                    "-NonInteractive",
                    "-Command",
                    "New-Item -ItemType Junction -Path 'workspace/link' -Target (Join-Path (Get-Location).Path 'outside') -ErrorAction Stop",
                ])
                .output()?;
            if !output.status.success() {
                return Err(io::Error::other(format!(
                    "could not create test junction: {}",
                    String::from_utf8_lossy(&output.stderr)
                )));
            }
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, &link)?;

        let requested = Path::new("link/sample.txt");
        let actual_target = workspace.join(requested).canonicalize();
        let expected_target = outside_file.canonicalize();
        let result = read_workspace_file(&workspace, requested);

        #[cfg(windows)]
        std::fs::remove_dir(&link)?;
        #[cfg(unix)]
        std::fs::remove_file(&link)?;
        std::fs::remove_file(&outside_file)?;
        std::fs::remove_dir(&outside)?;
        std::fs::remove_dir(&workspace)?;
        std::fs::remove_dir(&fixture)?;

        assert_eq!(actual_target?, expected_target?);
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
        Ok(())
    }
}
