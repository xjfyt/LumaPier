use super::{Candidate, LIMIT, excluded, id, name, png};
use std::{
    collections::HashSet,
    fs,
    io::{Read, Seek, SeekFrom},
    os::windows::{ffi::OsStrExt, fs::MetadataExt},
    path::{Path, PathBuf},
    process::Command,
};
use windows::{
    Win32::{
        Foundation::HWND,
        Graphics::Gdi::*,
        Security::WinTrust::*,
        Storage::FileSystem::*,
        System::Com::*,
        UI::{
            Shell::*,
            WindowsAndMessaging::{DI_NORMAL, DestroyIcon, DrawIconEx, HICON},
        },
    },
    core::{GUID, Interface, PCWSTR},
};

fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0]).collect()
}

fn folder(key: &GUID) -> Option<PathBuf> {
    // SAFETY: SHGetKnownFolderPath transfers a null-terminated COM allocation.
    let ptr = unsafe { SHGetKnownFolderPath(key, KF_FLAG_DONT_VERIFY, None) }.ok()?;
    let path = unsafe { ptr.to_string() };
    unsafe { CoTaskMemFree(Some(ptr.0.cast())) };
    let path = PathBuf::from(path.ok()?);
    local(&path).then_some(path)
}

// Only ordinary drive-letter paths. Reject redirects and reparse points on
// every component before descending into the user's start menu or desktop.
fn local(path: &Path) -> bool {
    let Some(s) = path.to_str() else { return false };
    let b = s.as_bytes();
    if b.len() < 4
        || !b[0].is_ascii_alphabetic()
        || &b[1..3] != b":\\"
        || s[3..]
            .split('\\')
            .any(|c| c.is_empty() || c.ends_with(['.', ' ']) || c.contains([':', '/', '"', '%']))
    {
        return false;
    }
    let root = wide(Path::new(&s[..3]));
    // SAFETY: root has only an ASCII drive letter, colon, backslash and NUL.
    if unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) } != 3 {
        return false;
    }
    let mut cur = PathBuf::from(&s[..3]);
    for part in s[3..].split('\\') {
        cur.push(part);
        if !fs::symlink_metadata(&cur)
            .is_ok_and(|m| m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0)
        {
            return false;
        }
    }
    true
}

fn shortcuts(dir: &Path, depth: usize, budget: &mut usize, out: &mut Vec<PathBuf>) {
    let Ok(children) = fs::read_dir(dir) else {
        return;
    };
    for entry in children.flatten() {
        if *budget == 0 {
            break;
        }
        *budget -= 1;
        let Ok(meta) = entry.metadata() else { continue };
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
            continue;
        }
        let p = entry.path();
        if meta.is_dir() && depth > 0 {
            shortcuts(&p, depth - 1, budget, out)
        } else if meta.is_file()
            && meta.len() <= 512 * 1024
            && p.extension().is_some_and(|s| s.eq_ignore_ascii_case("lnk"))
        {
            out.push(p)
        }
    }
}

fn target(shortcut: &Path) -> Option<PathBuf> {
    let file = wide(shortcut);
    let mut path = [0u16; 1024];
    let mut args = [0u16; 1024];
    // SAFETY: COM is initialized by scan. All outputs are writable buffers.
    // Never Resolve, run or follow an icon location from this shortcut.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let source: IPersistFile = link.cast().ok()?;
        source.Load(PCWSTR(file.as_ptr()), STGM_READ).ok()?;
        link.GetArguments(&mut args).ok()?;
        if args[0] != 0 {
            return None;
        }
        link.GetPath(&mut path, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32)
            .ok()?;
    }
    let end = path.iter().position(|&c| c == 0)?;
    if end == 0 || end == path.len() - 1 {
        return None;
    }
    Some(String::from_utf16(&path[..end]).ok()?.into())
}

fn windowed(path: &Path) -> Option<()> {
    let mut file = fs::File::open(path).ok()?;
    let mut header = [0u8; 96];
    file.read_exact(&mut header).ok()?;
    if &header[..2] != b"MZ" {
        return None;
    }
    let offset = u32::from_le_bytes(header[60..64].try_into().ok()?);
    file.seek(SeekFrom::Start(offset.into())).ok()?;
    file.read_exact(&mut header).ok()?;
    // PE signature, executable flag, not a DLL, PE32/PE32+, Windows GUI.
    (&header[..4] == b"PE\0\0"
        && header[22] & 2 != 0
        && header[23] & 0x20 == 0
        && matches!(&header[24..26], b"\x0b\x01" | b"\x0b\x02")
        && header[92..94] == [2, 0])
    .then_some(())
}

fn trusted(file: PCWSTR) -> bool {
    let mut info = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: file,
        ..Default::default()
    };
    let mut data = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        dwStateAction: WTD_STATEACTION_IGNORE,
        dwProvFlags: WTD_CACHE_ONLY_URL_RETRIEVAL,
        Anonymous: WINTRUST_DATA_0 { pFile: &mut info },
        ..Default::default()
    };
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    // SAFETY: Both structs and the NUL-terminated path live through the call.
    unsafe {
        WinVerifyTrust(
            HWND::default(),
            &mut action,
            (&mut data as *mut WINTRUST_DATA).cast(),
        ) == 0
    }
}

fn metadata(exe: &Path) -> Option<String> {
    let path = wide(exe);
    let file = PCWSTR(path.as_ptr());
    // SAFETY: Windows specifies the required capacity in bytes. Keep the
    // backing version resource alive during all string queries.
    let len = unsafe { GetFileVersionInfoSizeW(file, None) };
    if !(1..=1024 * 1024).contains(&len) {
        return None;
    }
    let mut bytes = vec![0u8; len as usize];
    unsafe { GetFileVersionInfoW(file, None, len, bytes.as_mut_ptr().cast()).ok()? };
    let query = |key: &str, text: bool| -> Option<Vec<u16>> {
        let wide = wide(Path::new(key));
        let mut ptr = std::ptr::null_mut();
        let mut n = 0;
        // SAFETY: Check the entire result lies inside bytes before copying.
        unsafe {
            VerQueryValueW(
                bytes.as_ptr().cast(),
                PCWSTR(wide.as_ptr()),
                &mut ptr,
                &mut n,
            )
        }
        .as_bool()
        .then_some(())?;
        let start = (ptr as usize).checked_sub(bytes.as_ptr() as usize)?;
        let len = (n as usize).checked_mul(if text { 2 } else { 1 })?;
        let range = bytes.get(start..start.checked_add(len)?)?;
        Some(
            range
                .as_chunks::<2>()
                .0
                .iter()
                .map(|p| u16::from_le_bytes([p[0], p[1]]))
                .collect(),
        )
    };
    let loc = query(r"\VarFileInfo\Translation", false)?;
    let read = |key: &str| -> Option<String> {
        let key = format!(
            r"\StringFileInfo\{:04x}{:04x}\{}",
            loc.first()?,
            loc.get(1)?,
            key
        );
        let raw = query(&key, true)?;
        Some(
            String::from_utf16(&raw)
                .ok()?
                .trim_end_matches('\0')
                .trim()
                .to_owned(),
        )
    };
    let vendor = read("CompanyName")?;
    let product = read("ProductName")?;
    let description = read("FileDescription")?;
    if [vendor.as_str(), product.as_str(), description.as_str()]
        .into_iter()
        .any(excluded)
    {
        return None;
    }
    let original = read("OriginalFilename").unwrap_or_default();
    if !original.is_empty()
        && (excluded(&original) || !exe.file_name()?.to_str()?.eq_ignore_ascii_case(&original))
    {
        return None;
    }
    Some(format!("{vendor}\0{product}\0{original}"))
}

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

pub(super) fn scan(wanted: Option<&str>) -> Vec<Candidate> {
    // An executor worker can already belong to an MTA. Keep Shell Link
    // operations on their own STA without switching the caller's apartment.
    let wanted = wanted.map(str::to_owned);
    std::thread::Builder::new()
        .name("desktop-shortcuts".into())
        .spawn(move || enumerate(wanted.as_deref()))
        .ok()
        .and_then(|task| task.join().ok())
        .unwrap_or_default()
}

fn enumerate(wanted: Option<&str>) -> Vec<Candidate> {
    if unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_err() {
        return vec![];
    }
    let _com = Apartment;
    let mut dirs: Vec<PathBuf> = [FOLDERID_ProgramFiles, FOLDERID_ProgramFilesX86]
        .iter()
        .filter_map(folder)
        .collect();
    if let Some(local) = folder(&FOLDERID_LocalAppData) {
        dirs.push(local.join("Programs"))
    }
    let mut files = Vec::new();
    for (key, depth) in [
        (FOLDERID_Desktop, 0),
        (FOLDERID_PublicDesktop, 0),
        (FOLDERID_Programs, 3),
        (FOLDERID_CommonPrograms, 3),
    ] {
        if let Some(dir) = folder(&key) {
            shortcuts(&dir, depth, &mut 1024, &mut files)
        }
    }
    // Only remember where to look first. Re-enumerate shortcuts, resolve
    // the current target and verify the signature on every launch.
    static HINTS: std::sync::Mutex<Vec<(String, PathBuf)>> = std::sync::Mutex::new(Vec::new());
    if let Some(wanted) = wanted
        && let Ok(hints) = HINTS.lock()
        && let Some((_, shortcut)) = hints.iter().find(|(id, _)| id == wanted)
        && let Some(index) = files.iter().position(|file| file == shortcut)
    {
        files.swap(0, index);
    }
    let mut seen = HashSet::new();
    let mut apps = Vec::new();
    for shortcut in files {
        let Some(name) = shortcut.file_stem().and_then(|s| s.to_str()).and_then(name) else {
            continue;
        };
        let Some(path) = target(&shortcut) else {
            continue;
        };
        if !path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
            || !dirs.iter().any(|d| path.starts_with(d))
            || !local(&path)
            || !path
                .file_name()
                .and_then(|v| v.to_str())
                .is_some_and(|v| !excluded(v))
            || !seen.insert(path.clone())
            || windowed(&path).is_none()
        {
            continue;
        }
        let Some(identity) = metadata(&path) else {
            continue;
        };
        let key = id(&path, &identity);
        let matched = wanted == Some(&key);
        if (wanted.is_some() && !matched) || !trusted(PCWSTR(wide(&path).as_ptr())) {
            continue;
        }
        if let Ok(mut hints) = HINTS.lock() {
            hints.retain(|(id, _)| id != &key);
            if hints.len() >= LIMIT {
                hints.remove(0);
            }
            hints.push((key.clone(), shortcut));
        }
        apps.push(Candidate {
            id: key,
            path,
            name,
        });
        if matched || apps.len() >= LIMIT {
            break;
        }
    }
    apps
}

pub(super) fn launch(path: &Path) -> Result<(), String> {
    let fail = "无法打开应用，请检查本机是否已安装";
    Command::new(path)
        .current_dir(path.parent().ok_or(fail)?)
        .spawn()
        .map(|_| ())
        .map_err(|_| fail.into())
}

pub(super) fn icon(path: &Path) -> String {
    let exe = wide(path);
    let mut icon = HICON::default();
    let mut rgba = [0u8; 4096];
    // SAFETY: Draw into an owned 32-bit top-down DIB. Restore or delete
    // its DC before releasing the bitmap, and release the icon on all paths.
    unsafe {
        if ExtractIconExW(PCWSTR(exe.as_ptr()), 0, Some(&mut icon), None, 1) != 1
            || icon.is_invalid()
        {
            return String::new();
        }
        let dc = CreateCompatibleDC(None);
        let mut ok = false;
        if !dc.is_invalid() {
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: 32,
                    biHeight: -32,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            if let Ok(bitmap) =
                CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)
            {
                let previous = SelectObject(dc, bitmap.into());
                if !bits.is_null() && !previous.is_invalid() {
                    bits.write_bytes(0, 4096);
                    if DrawIconEx(dc, 0, 0, icon, 32, 32, 0, None, DI_NORMAL).is_ok()
                        && GdiFlush().as_bool()
                    {
                        std::ptr::copy_nonoverlapping(
                            bits.cast::<u8>(),
                            rgba.as_mut_ptr(),
                            rgba.len(),
                        );
                        ok = true;
                    }
                    SelectObject(dc, previous);
                }
                let _ = DeleteObject(bitmap.into());
            }
            let _ = DeleteDC(dc);
        }
        let _ = DestroyIcon(icon);
        if !ok {
            return String::new();
        }
    }
    for p in rgba.as_chunks_mut::<4>().0 {
        p.swap(0, 2)
    }
    if rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
        return String::new();
    }
    png(&mut rgba)
}
pub(super) fn confirm_power(_restart: bool) -> Result<(), String> {
    const ERROR: &str = "无法打开 Windows 电源选项，请从开始菜单选择电源操作";
    // Windows provides one chooser for both actions. Never select the
    // operation for the user or fall back to a noninteractive shutdown.
    // SAFETY: the apartment is entered and left on this thread. The
    // dispatch interface is released before balancing either S_OK or S_FALSE.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED)
            .ok()
            .map_err(|_| ERROR)?;
        let result = CoCreateInstance(&Shell, None, CLSCTX_INPROC_SERVER)
            .and_then(|shell: IShellDispatch| shell.ShutdownWindows());
        CoUninitialize();
        result.map_err(|_| ERROR.into())
    }
}
