use anyhow::Result;
use std::{
    fs, io,
    path::{Path, PathBuf},
};

pub const FOLDERS: &[&str] = &[
    "초코파이",
    "붕어빵",
    "생과일케익",
    "아이스크림",
    "오렌지주스",
    "핫도그",
    "카스테라",
    "새우깡",
    "닭다리",
    "라면",
    "사과",
    "소보루한개",
    "소보루두개",
    "초콜릿한개",
    "초콜릿두개",
    "커피한잔",
    "큰식빵",
    "작은식빵",
    "삼각샌드위치",
    "사각샌드위치",
    "커피와초콜릿",
    "햄버거",
    "만두",
    "솜사탕",
    "감자",
    "우유",
    "하드",
    "팥빙수",
    "빼빼로",
    "밤빵",
    "김밥",
    "누드김밥",
    "수박",
    "빨간폴더",
    "파란폴더",
    "찢어진폴더",
    "워드문서",
    "엑셀문서",
    "파워포인트",
    "동영상",
    "음악",
];

/// 아이콘 매핑은 지원 압축 형식과 별개다.
pub fn archive_icon_number(ext: &str) -> Option<u16> {
    Some(match ext.to_ascii_lowercase().as_str() {
        "001" => 1,
        "ace" => 2,
        "alz" => 3,
        "arc" => 4,
        "arj" => 5,
        "b64" => 6,
        "bh" => 7,
        "bz" | "bz2" => 8,
        "cab" => 9,
        "ear" => 10,
        "enc" => 11,
        "gz" | "gzip" => 12,
        "ha" => 13,
        "ice" => 14,
        "jar" => 15,
        "lha" => 16,
        "lzh" => 17,
        "mim" => 18,
        "mime" => 19,
        "pak" => 20,
        "pk_" => 21,
        "pk3" => 22,
        "rar" | "cbr" => 23,
        "tar" => 24,
        "tgz" => 25,
        "uu" => 26,
        "uue" => 27,
        "war" => 28,
        "wal" => 29,
        "wsz" => 30,
        "xxe" => 31,
        "z" => 32,
        "zip" | "cbz" | "apk" | "epub" | "zipx" => 33,
        "zoo" => 34,
        "iso" => 35,
        "tbz" | "tbz2" => 36,
        "7z" => 37,
        "7z.001" => 38,
        "egg" => 39,
        _ => return None,
    })
}

pub fn bread_folder(parent: &Path) -> Result<PathBuf> {
    bread_folder_with(parent, None)
}

pub fn bread_folder_with(parent: &Path, choice: Option<usize>) -> Result<PathBuf> {
    anyhow::ensure!(
        choice.is_none_or(|id| id < FOLDERS.len()),
        "목록에 없는 아이콘입니다."
    );
    anyhow::ensure!(
        crate::paths::ensure_regular(parent)?.is_dir(),
        "폴더를 만들 위치를 지정하세요."
    );
    for i in 0..10000 {
        let id = choice.unwrap_or(i % FOLDERS.len());
        let name = FOLDERS[id];
        let count = if choice.is_some() {
            i
        } else {
            i / FOLDERS.len()
        };
        let path = if count == 0 {
            parent.join(name)
        } else {
            parent.join(format!("{} ({})", name, 1 + count))
        };
        match fs::create_dir(&path) {
            Ok(()) => {
                #[cfg(windows)]
                windows::decorate(&path, id).map_err(|e| {
                    anyhow::anyhow!(
                        "폴더를 만들었으나 아이콘을 설정하지 못했습니다. {} · {e}",
                        path.display()
                    )
                })?;
                return Ok(path);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
            Err(e) => return Err(e.into()),
        }
    }
    anyhow::bail!("사용할 수 있는 빵 폴더 이름이 없습니다.")
}

#[cfg(windows)]
mod windows {
    use super::*;
    use windows_sys::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};
    use winreg::{
        RegKey,
        enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WOW64_64KEY, KEY_WRITE},
    };
    const MARKER: &str = "BreadZip64.Rust.v1";
    pub(super) fn decorate(path: &Path, index: usize) -> Result<()> {
        use std::{
            io::Write,
            os::windows::{ffi::OsStrExt, fs::MetadataExt},
        };
        use windows_sys::Win32::{
            Storage::FileSystem::{
                FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_READONLY, FILE_ATTRIBUTE_SYSTEM,
                SetFileAttributesW,
            },
            UI::Shell::{SHCNE_UPDATEITEM, SHCNF_PATHW},
        };

        let exe = std::env::current_exe()?;
        let file = exe
            .to_str()
            .ok_or_else(|| anyhow::anyhow!("아이콘 경로를 읽을 수 없습니다."))?;
        anyhow::ensure!(
            !file.contains(['\r', '\n']),
            "아이콘 경로가 올바르지 않습니다."
        );
        let location = if let Some(net) = file.strip_prefix(r"\\?\UNC\") {
            format!(r"\\{net}")
        } else {
            file.trim_start_matches(r"\\?\").into()
        };
        let id = 130 + index;
        let ini = format!(
            "\u{feff}[.ShellClassInfo]\r\nIconResource={location},-{id}\r\nIconFile={location}\r\nIconIndex=-{id}\r\n"
        );
        let ini_path = path.join("desktop.ini");
        let data = ini
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>();
        fs::File::create_new(&ini_path)?.write_all(&data)?;
        let wide = |p: &Path| {
            p.as_os_str()
                .encode_wide()
                .chain(Some(0))
                .collect::<Vec<_>>()
        };
        let settings = wide(&ini_path);
        let folder = wide(path);
        let flags = path.metadata()?.file_attributes();
        // SAFETY: NUL로 끝나는 UTF-16 경로는 호출 중 유효하다.
        unsafe {
            if SetFileAttributesW(
                settings.as_ptr(),
                FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM,
            ) == 0
                || SetFileAttributesW(folder.as_ptr(), flags | FILE_ATTRIBUTE_READONLY) == 0
            {
                return Err(io::Error::last_os_error().into());
            }
            SHChangeNotify(
                SHCNE_UPDATEITEM as i32,
                SHCNF_PATHW,
                folder.as_ptr().cast(),
                std::ptr::null(),
            );
        }
        Ok(())
    }

    fn icon(path: &str, ext: &str) -> String {
        let index = if ext == "folder" {
            -136
        } else {
            archive_icon_number(ext).map_or(0, |n| -(200 + i32::from(n)))
        };
        format!("\"{path}\",{index}")
    }

    fn supported() -> impl Iterator<Item = &'static str> {
        crate::EXTENSIONS.iter().copied().filter(|e| *e != "001")
    }
    // 기본 앱은 바꾸지 않고 연결 후보만 등록한다.
    fn open_with(classes: &RegKey, path: &str, enable: bool) -> Result<()> {
        for ext in supported() {
            let prog = format!("BreadZip64.File.{ext}");
            let sub = format!(r".{ext}\OpenWithProgids");
            if enable {
                let key = classes.create_subkey(&prog)?.0;
                key.set_value("Owner", &MARKER)?;
                key.set_value("", &format!("{} 압축 파일 · 빵집 64", ext.to_uppercase()))?;
                key.create_subkey("DefaultIcon")?
                    .0
                    .set_value("", &icon(path, ext))?;
                key.create_subkey(r"shell\open\command")?
                    .0
                    .set_value("", &format!("\"{path}\" --open \"%1\""))?;
                classes.create_subkey(&sub)?.0.set_value(&prog, &"")?;
            } else if let Ok(k) = classes.open_subkey(&prog)
                && k.get_value::<String, _>("Owner")? == MARKER
            {
                if let Ok(k) = classes.open_subkey_with_flags(&sub, KEY_READ | KEY_WRITE)
                    && let Err(e) = k.delete_value(&prog)
                    && e.kind() != io::ErrorKind::NotFound
                {
                    return Err(e.into());
                }
                classes.delete_subkey_all(&prog)?;
            }
        }
        Ok(())
    }

    fn commands() -> Vec<(String, &'static str, &'static str, &'static str)> {
        let mut rows = Vec::new();
        for kind in ["*", "Directory"] {
            rows.push((
                format!(r"{kind}\shell\BreadZip64.Pack"),
                "빵집 64로 압축하기",
                "--pack",
                "%1",
            ));
        }
        rows.push((
            r"Directory\Background\shell\BreadZip64.Bread".into(),
            "빵 폴더 만들기",
            "--bread",
            "%V",
        ));
        for ext in supported() {
            for (verb, label, arg) in [
                ("Open", "빵집 64로 열기", "--open"),
                ("Smart", "빵집 64 · 알아서 풀기", "--smart"),
                ("Here", "빵집 64 · 여기에 풀기", "--here"),
            ] {
                rows.push((
                    format!(r"SystemFileAssociations\.{ext}\shell\BreadZip64.{verb}"),
                    label,
                    arg,
                    "%1",
                ));
            }
        }
        rows
    }

    fn root(write: bool) -> io::Result<RegKey> {
        RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(
            r"Software\Classes",
            KEY_WOW64_64KEY | KEY_READ | if write { KEY_WRITE } else { 0 },
        )
    }

    pub fn installed() -> bool {
        root(false)
            .and_then(|classes| classes.open_subkey(r"*\shell\BreadZip64.Pack"))
            .and_then(|key| key.get_value::<String, _>("Owner"))
            .is_ok_and(|owner| owner == MARKER)
    }

    pub fn configure(exe: &Path, enable: bool) -> Result<()> {
        let path = exe
            .to_str()
            .ok_or_else(|| anyhow::anyhow!("경로를 읽을 수 없습니다."))?;
        if enable {
            anyhow::ensure!(
                exe.is_absolute() && exe.is_file() && !path.contains('"'),
                "BreadZip64.exe의 위치를 확인하세요."
            );
        }
        let classes = if enable {
            RegKey::predef(HKEY_CURRENT_USER)
                .create_subkey_with_flags(
                    r"Software\Classes",
                    KEY_READ | KEY_WRITE | KEY_WOW64_64KEY,
                )?
                .0
        } else {
            match root(true) {
                Ok(k) => k,
                Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
                Err(e) => return Err(e.into()),
            }
        };
        let verbs = commands();
        let owned = verbs
            .iter()
            .map(|v| v.0.clone())
            .chain(supported().map(|ext| format!("BreadZip64.File.{ext}")));
        for key in owned {
            if let Ok(k) = classes.open_subkey(&key) {
                anyhow::ensure!(
                    k.get_value::<String, _>("Owner")
                        .is_ok_and(|owner| owner == MARKER),
                    "다른 프로그램이 사용하는 메뉴입니다. {key}"
                );
            }
        }
        open_with(&classes, path, enable)?;
        for (name, title, command, arg) in verbs {
            if enable {
                let key = classes.create_subkey(&name)?.0;
                key.set_value("Owner", &MARKER)?;
                key.set_value("", &title)?;
                let ext = match command {
                    "--open" => name
                        .split('\\')
                        .nth(1)
                        .unwrap_or("")
                        .trim_start_matches('.'),
                    "--bread" => "folder",
                    _ => "",
                };
                key.set_value("Icon", &icon(path, ext))?;
                key.set_value("MultiSelectModel", &"Single")?;
                let command_key = key.create_subkey("command")?.0;
                command_key.set_value("", &format!("\"{path}\" {command} \"{arg}\""))?;
            } else if let Ok(k) = classes.open_subkey(&name)
                && k.get_value::<String, _>("Owner")? == MARKER
            {
                classes.delete_subkey_all(name)?;
            }
        }
        // SAFETY: SHCNE_ASSOCCHANGED는 두 항목 포인터에 NULL을 받는다.
        unsafe {
            SHChangeNotify(
                SHCNE_ASSOCCHANGED as i32,
                SHCNF_IDLIST,
                std::ptr::null(),
                std::ptr::null(),
            )
        };
        Ok(())
    }
}

#[cfg(windows)]
pub use windows::{configure, installed};
#[cfg(not(windows))]
pub fn installed() -> bool {
    false
}

#[cfg(not(windows))]
pub fn configure(_exe: &Path, _enable: bool) -> Result<()> {
    anyhow::bail!("Windows 탐색기에서만 지원합니다.")
}
