use anyhow::{bail, Context, Result};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::{Component, Path, PathBuf},
    time::UNIX_EPOCH,
};
use walkdir::WalkDir;

#[derive(Clone, Debug)]
pub struct LocalFile {
    pub source: PathBuf,
    pub relative: String,
    pub size: u64,
    pub modified: u64,
}

pub fn modified(meta: &fs::Metadata) -> Result<u64> {
    Ok(meta
        .modified()?
        .duration_since(UNIX_EPOCH)?
        .as_millis()
        .try_into()?)
}
pub fn is_link(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}
pub fn scan(roots: &[String]) -> Result<(Vec<LocalFile>, Vec<String>)> {
    let mut files = Vec::new();
    let mut errors = Vec::new();
    for (index, root) in roots.iter().enumerate() {
        let root = Path::new(root);
        let meta = fs::symlink_metadata(root)
            .with_context(|| format!("Cannot access {}", root.display()))?;
        if is_link(&meta) {
            errors.push(format!("Skipped link: {}", root.display()));
            continue;
        }
        let label = root.file_name().and_then(|s| s.to_str()).unwrap_or("Root");
        let label = format!("{}-{}", index + 1, label.replace([':', '/', '\\'], "_"));
        let links = std::cell::RefCell::new(Vec::new());
        for item in WalkDir::new(root)
            .follow_links(false)
            .into_iter()
            .filter_entry(|e| {
                if e.path() == root {
                    return true;
                }
                match fs::symlink_metadata(e.path()) {
                    Ok(m) if is_link(&m) => {
                        links
                            .borrow_mut()
                            .push(format!("Skipped link or junction: {}", e.path().display()));
                        false
                    }
                    _ => true,
                }
            })
        {
            let e = match item {
                Ok(e) => e,
                Err(e) => {
                    errors.push(e.to_string());
                    continue;
                }
            };
            let m = match fs::symlink_metadata(e.path()) {
                Ok(m) => m,
                Err(e) => {
                    errors.push(e.to_string());
                    continue;
                }
            };
            if is_link(&m) || !m.is_file() {
                continue;
            }
            let tail = e.path().strip_prefix(root).unwrap_or(Path::new(""));
            let relative = if tail.as_os_str().is_empty() {
                label.clone()
            } else {
                format!("{}/{}", label, tail.to_string_lossy().replace('\\', "/"))
            };
            if let Err(err) = safe_relative(&relative) {
                errors.push(format!("{}: {err}", e.path().display()));
                continue;
            }
            match modified(&m) {
                Ok(time) => files.push(LocalFile {
                    source: e.path().to_owned(),
                    relative,
                    size: m.len(),
                    modified: time,
                }),
                Err(err) => errors.push(format!("{}: {err}", e.path().display())),
            }
        }
        errors.extend(links.into_inner());
    }
    Ok((files, errors))
}
pub fn hash_reader(mut reader: impl Read) -> Result<(String, u64)> {
    let mut hash = Sha256::new();
    let mut buf = vec![0; 1024 * 1024];
    let mut size = 0;
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
        size += n as u64;
    }
    Ok((format!("{:x}", hash.finalize()), size))
}
pub fn hash_file(path: &Path) -> Result<String> {
    Ok(hash_reader(fs::File::open(path)?)?.0)
}
pub fn unchanged(file: &LocalFile) -> Result<bool> {
    let m = fs::symlink_metadata(&file.source)?;
    Ok(!is_link(&m) && m.is_file() && m.len() == file.size && modified(&m)? == file.modified)
}
pub fn safe_relative(name: &str) -> Result<PathBuf> {
    if name.is_empty() || name.contains(['\\', ':', '\0']) || name.starts_with('/') {
        bail!("Unsafe relative path");
    }
    let mut out = PathBuf::new();
    for part in name.split('/') {
        if part.is_empty()
            || part == "."
            || part == ".."
            || part.ends_with([' ', '.'])
            || part
                .chars()
                .any(|c| c.is_control() || "<>\"|?*".contains(c))
        {
            bail!("Unsafe path component");
        }
        let stem = part.split('.').next().unwrap_or("").to_ascii_uppercase();
        if matches!(
            stem.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        ) || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit())
        {
            bail!("Reserved Windows filename");
        }
        if stem
            .strip_prefix("COM")
            .or_else(|| stem.strip_prefix("LPT"))
            .is_some_and(|n| matches!(n, "¹" | "²" | "³"))
        {
            bail!("Reserved Windows filename");
        }
        out.push(part);
    }
    if out.components().any(|c| !matches!(c, Component::Normal(_))) {
        bail!("Unsafe path");
    }
    Ok(out)
}
pub fn ensure_no_links(path: &Path) -> Result<()> {
    for p in path.ancestors() {
        if let Ok(m) = fs::symlink_metadata(p) {
            if is_link(&m) {
                bail!("Links and junctions are not allowed in the destination");
            }
        }
    }
    Ok(())
}
pub fn protected(path: &Path) -> bool {
    let text = path.to_string_lossy().replace('/', "\\").to_lowercase();
    let parts: Vec<_> = text.split('\\').filter(|s| !s.is_empty()).collect();
    if parts.iter().any(|p| {
        matches!(
            *p,
            "windows"
                | "program files"
                | "program files (x86)"
                | "programdata"
                | "system volume information"
                | "$recycle.bin"
                | "recovery"
                | "boot"
                | "appdata"
                | "cloudvault"
        )
    }) {
        return true;
    }
    let ext = path
        .extension()
        .and_then(|x| x.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(
        ext.as_str(),
        "db" | "sqlite"
            | "sqlite3"
            | "mdb"
            | "accdb"
            | "pst"
            | "ost"
            | "sys"
            | "dll"
            | "exe"
            | "key"
            | "pem"
            | "pfx"
            | "vhd"
            | "vhdx"
            | "lock"
            | "wal"
            | "shm"
    )
}
pub fn write_new(path: &Path, data: &[u8]) -> Result<()> {
    ensure_no_links(path)?;
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    f.write_all(data)?;
    f.sync_all()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_windows_traversal() {
        for s in [
            "../x", "/x", "C:/x", "a\\b", "a//b", "nul.txt", "x/COM1", "a.",
        ] {
            assert!(safe_relative(s).is_err(), "{s}");
        }
        assert!(safe_relative("1-Documents/हेलो.txt").is_ok());
    }
    #[test]
    fn scan_and_hash_real_files() -> Result<()> {
        let t = tempfile::tempdir()?;
        fs::write(t.path().join("empty.txt"), [])?;
        let (f, e) = scan(&[t.path().display().to_string()])?;
        assert_eq!(f.len(), 1);
        assert!(e.is_empty());
        assert!(unchanged(&f[0])?);
        assert_eq!(
            hash_file(&f[0].source)?,
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        fs::write(&f[0].source, b"changed")?;
        assert!(!unchanged(&f[0])?);
        Ok(())
    }
    #[test]
    fn protects_system_and_database_paths() {
        assert!(protected(Path::new(r"C:\Windows\System32\x")));
        assert!(protected(Path::new(r"D:\Work\live.sqlite")));
    }
}
