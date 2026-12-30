use std::fs::{self, Metadata};
use std::io;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use serde_json::{Value, json};

const MAX_FILE_BYTES: usize = 16 * 1024;
const MAX_PATH_BYTES: usize = 512;
const MAX_QUERY_BYTES: usize = 128;
const MAX_SEARCH_ENTRIES: usize = 512;
const MAX_SEARCH_FILES: usize = 64;
const MAX_SEARCH_MATCHES: usize = 10;
const MAX_LINE_BYTES: usize = 240;
const READ_RESULT_BYTES: usize = 8 * 1024;
const READ_FILE: &str = "read_file";
const SEARCH_TEXT: &str = "search_text";

pub(super) fn is_registered(name: &str) -> bool {
    matches!(name, READ_FILE | SEARCH_TEXT)
}

pub(super) fn definitions() -> Value {
    json!([
        {
            "type": "function",
            "function": {
                "name": READ_FILE,
                "description": "Read a UTF-8 source or documentation file inside the current workspace. Use a relative path.",
                "parameters": {
                    "type": "object", "required": ["path"], "additionalProperties": false,
                    "properties": {"path": {"type": "string", "maxLength": MAX_PATH_BYTES}}
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": SEARCH_TEXT,
                "description": "Find a case-sensitive literal string in workspace source and documentation. Returns paths, line numbers, and excerpts.",
                "parameters": {
                    "type": "object", "required": ["query"], "additionalProperties": false,
                    "properties": {"query": {"type": "string", "maxLength": MAX_QUERY_BYTES}}
                }
            }
        }
    ])
}

pub(super) fn execute(root: &Path, name: &str, arguments: &Value) -> Value {
    let result = match name {
        READ_FILE => string_argument(arguments, "path", MAX_PATH_BYTES)
            .and_then(|path| read_source_file(root, Path::new(path)))
            .map(|text| {
                let excerpt = excerpt(&text, READ_RESULT_BYTES);
                json!({"text": excerpt, "truncated": excerpt.len() < text.len()})
            }),
        SEARCH_TEXT => string_argument(arguments, "query", MAX_QUERY_BYTES)
            .and_then(|query| search_workspace(root, query)),
        _ => Err(io::Error::new(io::ErrorKind::InvalidInput, "unknown tool")),
    };

    match result {
        Ok(data) => json!({"ok": true, "data": data}),
        Err(error) => json!({"ok": false, "error": error.to_string()}),
    }
}

fn string_argument<'a>(arguments: &'a Value, key: &str, limit: usize) -> io::Result<&'a str> {
    arguments
        .as_object()
        .filter(|object| object.len() == 1)
        .and_then(|object| object.get(key))
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty() && value.len() <= limit)
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("expected only a nonblank '{key}' string of at most {limit} bytes"),
            )
        })
}

fn visible_name(part: &str) -> bool {
    let lower = part.to_ascii_lowercase();
    !part.starts_with('.')
        && !part.ends_with(['.', ' '])
        && !part.chars().any(|ch| ch.is_control() || ch == ':')
        && !matches!(lower.as_str(), "target" | "node_modules" | "vendor")
        && !matches!(
            lower.split('.').next(),
            Some("secret" | "secrets" | "credentials" | "passwords" | "tokens")
        )
}

fn source_file(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(visible_name)
        && path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| matches!(ext, "rs" | "toml" | "md" | "txt"))
}

fn is_link(metadata: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    metadata.file_type().is_symlink()
}

fn read_source_file(root: &Path, requested: &Path) -> io::Result<String> {
    let denied = || {
        io::Error::new(
            io::ErrorKind::PermissionDenied,
            "expected a visible workspace source or documentation file without links",
        )
    };
    if !source_file(requested) {
        return Err(denied());
    }
    let mut path = root.to_path_buf();
    for component in requested.components() {
        let Component::Normal(part) = component else {
            return Err(denied());
        };
        if !part.to_str().is_some_and(visible_name) {
            return Err(denied());
        }
        path.push(part);
        if is_link(&fs::symlink_metadata(&path)?) {
            return Err(denied());
        }
    }
    read_workspace_file(root, requested)
}

fn search_workspace(root: &Path, query: &str) -> io::Result<Value> {
    let mut pending = vec![PathBuf::new()];
    let mut files = Vec::new();
    let mut entries = 0;
    let mut limited = false;

    'walk: while let Some(directory) = pending.pop() {
        let resolved = root.join(&directory).canonicalize()?;
        if !resolved.starts_with(root) || is_link(&fs::symlink_metadata(root.join(&directory))?) {
            continue;
        }
        for entry in fs::read_dir(resolved)? {
            if entries == MAX_SEARCH_ENTRIES {
                limited = true;
                break 'walk;
            }
            entries += 1;
            let entry = entry?;
            let name = entry.file_name();
            if !name.to_str().is_some_and(visible_name) {
                continue;
            }
            let metadata = fs::symlink_metadata(entry.path())?;
            if is_link(&metadata) {
                continue;
            }
            let path = directory.join(name);
            if metadata.is_dir() {
                pending.push(path);
            } else if metadata.is_file() && source_file(&path) {
                files.push(path);
            }
        }
    }

    files.sort_unstable();
    limited |= files.len() > MAX_SEARCH_FILES;
    let mut matches = Vec::new();
    let mut skipped_files = 0;
    'files: for file in files.into_iter().take(MAX_SEARCH_FILES) {
        let text = match read_source_file(root, &file) {
            Ok(text) => text,
            Err(_) => {
                skipped_files += 1;
                continue;
            }
        };
        for (index, line) in text.lines().enumerate() {
            let Some(offset) = line.find(query) else {
                continue;
            };
            if matches.len() == MAX_SEARCH_MATCHES {
                limited = true;
                break 'files;
            }
            let start = if line.len() > MAX_LINE_BYTES {
                line.floor_char_boundary(
                    offset.saturating_sub((MAX_LINE_BYTES - MAX_QUERY_BYTES) / 2),
                )
            } else {
                0
            };
            let snippet = excerpt(&line[start..], MAX_LINE_BYTES);
            matches.push(json!({
                "path": file,
                "line": index + 1,
                "text": snippet,
                "truncated": start > 0 || snippet.len() < line.len() - start,
            }));
        }
    }
    Ok(json!({"matches": matches, "limit_reached": limited, "skipped_files": skipped_files}))
}

fn excerpt(text: &str, limit: usize) -> &str {
    &text[..text.floor_char_boundary(limit)]
}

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
        let tool_result = execute(&root, READ_FILE, &json!({"path": "sample.txt"}));

        std::fs::remove_file(root.join(requested))?;
        std::fs::remove_dir(&root)?;

        let error = result.unwrap_err();
        assert!(error.to_string().contains("16 KiB"));
        assert_eq!(tool_result["ok"], false);
        assert!(tool_result["error"].as_str().unwrap().contains("16 KiB"));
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
        let tool_result = execute(&workspace, READ_FILE, &json!({"path": "link/sample.txt"}));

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
        assert_eq!(tool_result["ok"], false);
        Ok(())
    }

    #[test]
    fn rejects_unregistered_tools_and_invalid_arguments() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        for (tool, arguments) in [
            ("write_file", json!({"path": "Cargo.toml"})),
            (READ_FILE, json!({"path": "Cargo.toml", "extra": true})),
            (READ_FILE, json!({"path": "../Cargo.toml"})),
            (READ_FILE, json!({"path": ".git/config"})),
            (SEARCH_TEXT, json!({"query": 42})),
            (
                SEARCH_TEXT,
                json!({"query": " ".repeat(MAX_QUERY_BYTES + 1)}),
            ),
        ] {
            assert_eq!(execute(root, tool, &arguments)["ok"], false);
        }
    }

    #[test]
    fn searches_nested_files_and_limits_matches() -> io::Result<()> {
        let fixture = std::env::temp_dir().join(format!("cham-search-{}", std::process::id()));
        fs::create_dir(&fixture)?;
        let root = fixture.canonicalize()?;
        let nested = root.join("src");
        fs::create_dir(&nested)?;
        let first = root.join("a.md");
        let second = nested.join("b.rs");
        let hidden = root.join(".hidden.txt");
        fs::write(&first, "heading\nneedle in first")?;
        fs::write(&second, "needle in second\n".repeat(11))?;
        fs::write(&hidden, "needle in hidden file")?;

        let result = execute(&root, SEARCH_TEXT, &json!({"query": "needle"}));
        let missing = execute(&root, SEARCH_TEXT, &json!({"query": "absent"}));

        fs::remove_file(hidden)?;
        fs::remove_file(second)?;
        fs::remove_file(first)?;
        fs::remove_dir(nested)?;
        fs::remove_dir(&root)?;

        assert_eq!(result["ok"], true);
        let matches = result["data"]["matches"].as_array().unwrap();
        assert_eq!(matches.len(), MAX_SEARCH_MATCHES);
        assert_eq!(matches[0]["path"], "a.md");
        assert_eq!(matches[0]["line"], 2);
        assert_eq!(matches[1]["line"], 1);
        assert!(
            matches
                .iter()
                .all(|entry| entry["text"] != "needle in hidden file")
        );
        assert_eq!(result["data"]["limit_reached"], true);
        assert_eq!(missing["data"]["matches"], json!([]));
        Ok(())
    }
}
