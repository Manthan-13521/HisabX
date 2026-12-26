//! Copy only the bundled instructions, never ledger data or credentials.
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Write},
    path::Path,
};
const GUIDE: &[u8] = include_bytes!("../../skills/hisab-daily-entry/SKILL.md");
// Recognize only the unedited guide shipped with Hisab 1.0.4.
const V104_LEN: u64 = 3314;
const V104_SHA256: &str = "cd7046a1337da7f536aeaf7cf6efda18ff740b045f5eccc6aa5a02c321eeaf26";
const TARGETS: [(&str, &str); 3] = [
    ("Codex", ".agents/skills"),
    ("Claude Code", ".claude/skills"),
    ("Antigravity", ".gemini/config/skills"),
];

fn linked(m: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        m.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        m.is_symlink()
    }
}

fn sync_one(home: &Path, root: &str, enable: bool) -> io::Result<()> {
    let mut dir = home.to_owned();
    for part in root.split('/').chain(["hisab-daily-entry"]) {
        dir.push(part);
        if enable {
            match fs::create_dir(&dir) {
                Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
                _ => {}
            }
        }
        match fs::symlink_metadata(&dir) {
            Ok(m) if m.is_dir() && !linked(&m) => {}
            Err(e) if !enable && e.kind() == io::ErrorKind::NotFound => return Ok(()),
            _ => return Err(io::Error::other("Unsafe skill directory")),
        }
    }
    let file = dir.join("SKILL.md");
    match fs::symlink_metadata(&file) {
        Ok(m) => {
            if linked(&m) || !m.is_file() || (m.len() != GUIDE.len() as u64 && m.len() != V104_LEN)
            {
                return Err(io::Error::other("Different skill already exists"));
            }
            let existing = fs::read(&file)?;
            let current = existing == GUIDE;
            if !current && format!("{:x}", Sha256::digest(&existing)) != V104_SHA256 {
                return Err(io::Error::other("Different skill already exists"));
            }
            if !enable {
                fs::remove_file(file)?;
                let _ = fs::remove_dir(dir);
            } else if !current {
                let mut staged = tempfile::NamedTempFile::new_in(dir)?;
                staged.write_all(GUIDE)?;
                staged.persist(file).map_err(|e| e.error)?;
            }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            if enable {
                let mut staged = tempfile::NamedTempFile::new_in(dir)?;
                staged.write_all(GUIDE)?;
                staged.persist_noclobber(file).map_err(|e| e.error)?;
            }
        }
        Err(e) => return Err(e),
    }
    Ok(())
}

pub(crate) fn sync(home: &Path, enable: bool) -> Vec<&'static str> {
    TARGETS
        .iter()
        .filter_map(|&(name, root)| sync_one(home, root, enable).err().map(|_| name))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn installs_repeats_and_removes_only_unmodified_guides() {
        let home = tempfile::tempdir().unwrap();
        let p = home.path();
        for _ in 0..5 {
            assert!(sync(p, true).is_empty());
            for (_, root) in TARGETS {
                assert_eq!(
                    fs::read(p.join(root).join("hisab-daily-entry/SKILL.md")).unwrap(),
                    GUIDE
                );
            }
        }
        let custom = p.join(".claude/skills/hisab-daily-entry/SKILL.md");
        let mut edited = GUIDE.to_vec();
        edited[0] = b'!';
        fs::write(&custom, &edited).unwrap();
        for enable in [true, false, false] {
            assert_eq!(sync(p, enable), vec!["Claude Code"]);
            assert_eq!(fs::read(&custom).unwrap(), edited);
        }
        assert!(!p.join(".agents/skills/hisab-daily-entry/SKILL.md").exists());
        assert!(!p
            .join(".gemini/config/skills/hisab-daily-entry/SKILL.md")
            .exists());
    }
    #[cfg(unix)]
    #[test]
    fn refuses_redirected_skill_folder() {
        let home = tempfile::tempdir().unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(elsewhere.path(), home.path().join(".agents")).unwrap();
        assert_eq!(sync(home.path(), true), vec!["Codex"]);
        assert!(!elsewhere.path().join("skills").exists());
    }
}
