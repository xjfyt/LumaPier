//! Only paths returned by the local file picker are ever opened. Names from
//! the network are suggestions for the save dialog, never path components.
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};
use uuid::Uuid;

pub(super) const LIMIT: usize = 64 * 1024 * 1024;
const READ: &str = "无法读取文件，请重新选择";
const SIZE: &str = "请选择非空文件，大小不能超过 64 MB";
const WRITE: &str = "无法保存文件，请检查空间或换一个位置";
const EXISTS: &str = "已有同名文件，请换个名字再接收";

pub(super) fn valid_name(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_uppercase();
    !name.is_empty() && name.len()<=240 && name.trim()==name && !name.ends_with('.')
        && !name.chars().any(|c|c.is_control() || matches!(c,'/'|'\\'|':'|'*'|'?'|'"'|'<'|'>'|'|'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
        && !matches!(stem.as_str(),"CON"|"PRN"|"AUX"|"NUL"|"CONIN$"|"CONOUT$")
        && !["COM","LPT"].iter().any(|p|stem.strip_prefix(p).is_some_and(|n|matches!(n,"0"|"1"|"2"|"3"|"4"|"5"|"6"|"7"|"8"|"9"|"¹"|"²"|"³")))
}

pub(super) fn digest(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

// Pin the exact file chosen by the sender; opening its path again after a
// long wait could silently switch to a replacement file or a symlink.
pub(super) struct Source {
    file: File,
    pub name: String,
    pub size: usize,
    modified: SystemTime,
}

impl Source {
    pub fn open(path: &Path) -> Result<Self, &'static str> {
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .filter(|s| valid_name(s))
            .ok_or("文件名不适合传输，请修改名称后重试")?;
        if !path.is_absolute() || !fs::symlink_metadata(path).map_err(|_| READ)?.is_file() {
            return Err(READ);
        }
        let file = File::open(path).map_err(|_| READ)?;
        let meta = file.metadata().map_err(|_| READ)?;
        if !meta.is_file() || !(1..=LIMIT as u64).contains(&meta.len()) {
            return Err(SIZE);
        }
        Ok(Self {
            file,
            name: name.into(),
            size: meta.len() as usize,
            modified: meta.modified().map_err(|_| READ)?,
        })
    }

    fn unchanged(&self) -> Result<(), &'static str> {
        let meta = self.file.metadata().map_err(|_| READ)?;
        if meta.len() != self.size as u64 || meta.modified().map_err(|_| READ)? != self.modified {
            return Err("文件已变化，请重新选择");
        }
        Ok(())
    }

    pub fn read(mut self) -> Result<(Vec<u8>, String), &'static str> {
        self.unchanged()?;
        let mut data = Vec::new();
        data.try_reserve_exact(self.size)
            .map_err(|_| "可用内存不足")?;
        data.resize(self.size, 0);
        self.file.read_exact(&mut data).map_err(|_| READ)?;
        self.unchanged()?;
        let sha = digest(&data);
        Ok((data, sha))
    }
}

#[cfg(test)]
fn selected(path: &Path) -> Result<(String, Vec<u8>, String), &'static str> {
    let source = Source::open(path)?;
    let name = source.name.clone();
    let (data, sha) = source.read()?;
    Ok((name, data, sha))
}

pub(super) fn destination(path: &Path) -> Result<(), &'static str> {
    if !path.is_absolute()
        || !path
            .file_name()
            .and_then(|s| s.to_str())
            .is_some_and(valid_name)
    {
        return Err("请选择有效的文件名");
    }
    match fs::symlink_metadata(path) {
        Ok(_) => Err(EXISTS),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        _ => Err(WRITE),
    }
}

pub(super) struct Staged {
    temp: PathBuf,
    destination: PathBuf,
}
impl Drop for Staged {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.temp);
    }
}
impl Staged {
    pub(super) fn prepare(
        path: PathBuf,
        data: Vec<u8>,
        expected: &str,
    ) -> Result<Self, &'static str> {
        if !(1..=LIMIT).contains(&data.len()) || digest(&data) != expected {
            return Err("文件校验失败，已取消保存");
        }
        destination(&path)?;
        let temp = path.with_file_name(format!(".lumapier-{}.part", Uuid::new_v4()));
        let mut opts = OpenOptions::new();
        opts.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut file = opts.open(&temp).map_err(|_| WRITE)?;
        let stage = Self {
            temp,
            destination: path,
        };
        file.write_all(&data)
            .and_then(|_| file.sync_all())
            .map_err(|_| WRITE)?;
        drop(file);
        Ok(stage)
    }

    // One final, atomic, no-replace operation after the UI rechecks the grant.
    // A plain rename would silently overwrite another file on Unix.
    pub(super) fn commit(self) -> Result<(), &'static str> {
        fs::hard_link(&self.temp, &self.destination).map_err(|e| match e.kind() {
            std::io::ErrorKind::AlreadyExists => EXISTS,
            _ => "当前位置无法安全保存文件，请选择本机其他文件夹",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsafe_or_disguised_names_are_never_offered_to_the_picker() {
        for name in [
            "",
            " ",
            ".",
            "..",
            "a/b",
            "folder\\report",
            "NUL.txt",
            "a:stream",
            "aux .txt",
            "Com¹",
            "Lpt9.zip",
            "setup\u{202e}gnp.exe",
            "file.",
            "abc\n",
            " a",
            "c:\\abc",
        ] {
            assert!(!valid_name(name), "{name:?}");
        }
        assert!(valid_name("照片 2026.jpg"));
        assert!(!valid_name(&"字".repeat(81)));
    }

    #[test]
    fn receiver_checks_digest_then_publishes_once_without_overwriting() {
        let dir = std::env::temp_dir().join(Uuid::new_v4().to_string());
        fs::create_dir(&dir).unwrap();
        let path = dir.join("document.pdf");
        let bytes = b"fixture".to_vec();
        let sha = digest(&bytes);
        assert!(Staged::prepare(path.clone(), bytes.clone(), "bad").is_err());
        let stage = || Staged::prepare(path.clone(), bytes.clone(), &sha).unwrap();
        drop(stage());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
        let first = stage();
        let second = stage();
        assert!(!path.exists());
        first.commit().unwrap();
        assert!(second.commit().is_err());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        assert_eq!(
            selected(&path).unwrap(),
            ("document.pdf".to_string(), bytes, sha)
        );
        assert!(destination(&path).is_err());
        fs::remove_file(&path).unwrap();
        let empty = File::create_new(&path).unwrap();
        assert!(selected(&path).is_err());
        empty.set_len(LIMIT as u64 + 1).unwrap();
        drop(empty);
        assert!(selected(&path).is_err());
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
