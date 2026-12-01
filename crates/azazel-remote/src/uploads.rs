//! Files a browser uploads: where they go and under what name. The folder is the session's own,
//! so an agent can read what was sent; nothing is ever replaced.

use std::io::Write;
use std::path::Path;

use serde::Serialize;

/// Where uploads go, below the session's folder.
pub(crate) const FOLDER: [&str; 2] = [".azazel", "uploads"];
const MAX_NAME: usize = 100;

#[derive(Debug, Serialize)]
pub(crate) struct Saved {
    /// Relative to the session's folder, with `/`.
    pub path: String,
    pub name: String,
    pub size: u64,
}

pub(crate) fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    let hex = |b: u8| (b as char).to_digit(16);
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() && hex(bytes[i + 1]).is_some() && hex(bytes[i + 2]).is_some() => {
                out.push((hex(bytes[i + 1]).unwrap_or(0) * 16 + hex(bytes[i + 2]).unwrap_or(0)) as u8);
                i += 3;
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A name that is one plain file name on every system: no folders, no control characters or
/// `<>:"|?*`, no leading or trailing dots and spaces, no reserved Windows device name, at most
/// 100 characters with the extension kept.
pub(crate) fn sanitise(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let cleaned: String = last
        .chars()
        .map(|c| {
            if c.is_control() || "<>:\"|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let cleaned = cleaned.trim_matches(|c: char| c == '.' || c.is_whitespace());
    let (stem, ext) = match cleaned.rfind('.') {
        Some(at) if at > 0 && cleaned.len() - at <= 16 => cleaned.split_at(at),
        _ => (cleaned, ""),
    };
    let mut stem: String = stem
        .chars()
        .take(MAX_NAME.saturating_sub(ext.chars().count()))
        .collect();
    let upper = stem.to_ascii_uppercase();
    let numbered = |p: &str| upper.len() == 4 && upper.starts_with(p) && upper.as_bytes()[3].is_ascii_digit();
    let reserved =
        ["CON", "PRN", "AUX", "NUL"].contains(&upper.as_str()) || numbered("COM") || numbered("LPT");
    if stem.is_empty() {
        stem = "upload".to_string();
    } else if reserved {
        stem = format!("upload-{stem}");
    }
    format!("{stem}{ext}")
}

/// A real folder, not a link: uploads never follow one out of the session's folder.
fn plain_folder(path: &Path) -> Result<(), String> {
    match std::fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() && !meta.file_type().is_symlink() => Ok(()),
        Ok(_) => Err("the uploads folder is not a plain folder".to_string()),
        Err(_) => std::fs::create_dir(path).map_err(|e| format!("could not make the uploads folder: {e}")),
    }
}

/// Saves `bytes` under a sanitised `name` in the uploads folder of `cwd`; a name taken gets
/// ` (2)`, ` (3)` … before its extension. The file is created exclusively, so two uploads of one
/// name cannot meet in one file.
pub(crate) fn save(cwd: &Path, name: &str, bytes: &[u8]) -> Result<Saved, String> {
    if !cwd.is_dir() {
        return Err("the session's folder is not there".to_string());
    }
    let mut dir = cwd.to_path_buf();
    for part in FOLDER {
        dir.push(part);
        plain_folder(&dir)?;
    }
    // Uploads are the person's files, not the project's: keep git from picking them up. The
    // project's own .gitignore is left alone; an existing file here is not replaced.
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dir.join(".gitignore"))
    {
        Ok(mut f) => f
            .write_all(b"*\n")
            .map_err(|e| format!("could not write the uploads .gitignore: {e}"))?,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(format!("could not write the uploads .gitignore: {e}")),
    }
    let name = sanitise(name);
    let (stem, ext) = match name.rfind('.') {
        Some(at) if at > 0 => name.split_at(at),
        _ => (name.as_str(), ""),
    };
    for n in 1..1000 {
        let candidate = if n == 1 {
            name.clone()
        } else {
            format!("{stem} ({n}){ext}")
        };
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(dir.join(&candidate))
        {
            Ok(mut file) => {
                if let Err(e) = file.write_all(bytes).and_then(|()| file.sync_all()) {
                    drop(file);
                    let _ = std::fs::remove_file(dir.join(&candidate));
                    return Err(format!("could not write the file: {e}"));
                }
                return Ok(Saved {
                    path: format!("{}/{}/{candidate}", FOLDER[0], FOLDER[1]),
                    name: candidate,
                    size: bytes.len() as u64,
                });
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(format!("could not write the file: {e}")),
        }
    }
    Err("too many files of that name".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_one_plain_file_name() {
        assert_eq!(sanitise("../../etc/passwd"), "passwd");
        assert_eq!(sanitise(r"C:\Users\x\a b.png"), "a b.png");
        assert_eq!(sanitise("a<b>:c|d?.txt"), "a_b__c_d_.txt");
        assert_eq!(sanitise("  ..hidden. "), "hidden");
        assert_eq!(sanitise(""), "upload");
        assert_eq!(sanitise(".."), "upload");
        assert_eq!(sanitise("nul.txt"), "upload-nul.txt");
        assert_eq!(sanitise("COM1"), "upload-COM1");
        assert_eq!(sanitise("a\u{0}\nb"), "a__b");
        let long = format!("{}.jpeg", "x".repeat(300));
        assert_eq!(sanitise(&long).chars().count(), MAX_NAME);
        assert!(sanitise(&long).ends_with(".jpeg"));
    }

    #[test]
    fn a_name_that_is_taken_gets_a_suffix_and_nothing_is_replaced() {
        let tmp = tempfile::tempdir().unwrap();
        let first = save(tmp.path(), "a.txt", b"one").unwrap();
        let second = save(tmp.path(), "a.txt", b"two").unwrap();
        let third = save(tmp.path(), "../a.txt", b"three").unwrap();
        assert_eq!(
            [first.path.as_str(), second.name.as_str(), third.name.as_str()],
            [".azazel/uploads/a.txt", "a (2).txt", "a (3).txt"]
        );
        let dir = tmp.path().join(".azazel/uploads");
        assert_eq!(std::fs::read(dir.join("a.txt")).unwrap(), b"one");
        assert_eq!(std::fs::read(dir.join("a (2).txt")).unwrap(), b"two");
    }

    #[test]
    fn the_uploads_folder_ignores_itself_and_the_projects_gitignore_is_untouched() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join(".gitignore"), "target\n").unwrap();
        save(tmp.path(), "a.txt", b"one").unwrap();
        save(tmp.path(), ".gitignore", b"mine").unwrap();
        let dir = tmp.path().join(".azazel/uploads");
        assert_eq!(std::fs::read_to_string(dir.join(".gitignore")).unwrap(), "*\n");
        assert_eq!(
            std::fs::read_to_string(tmp.path().join(".gitignore")).unwrap(),
            "target\n"
        );
    }

    #[test]
    fn an_uploads_folder_that_is_a_link_is_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let out = tmp.path().join("elsewhere");
        std::fs::create_dir_all(&out).unwrap();
        let cwd = tmp.path().join("proj");
        std::fs::create_dir_all(cwd.join(".azazel")).unwrap();
        let link = cwd.join(".azazel/uploads");
        #[cfg(unix)]
        let made = std::os::unix::fs::symlink(&out, &link).is_ok();
        #[cfg(windows)]
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(&out)
            .output()
            .is_ok_and(|o| o.status.success());
        if made {
            assert!(save(&cwd, "a.txt", b"x").is_err());
            assert_eq!(std::fs::read_dir(&out).unwrap().count(), 0);
        }
    }

    #[test]
    fn percent_decoding_reads_utf8() {
        assert_eq!(percent_decode("a%20b%C3%A9+c%zz%4"), "a bé c%zz%4");
    }
}
