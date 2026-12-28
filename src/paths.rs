use crate::{Entry, Progress, add_size, reserve_items};
use anyhow::{Result, ensure};
use std::path::Path;

pub fn parent_dir(path: &Path) -> &Path {
    path.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
}

pub fn archive_stem(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let lower = name.to_ascii_lowercase();
    for ext in [
        ".tar.gz",
        ".tar.bz2",
        ".tar.xz",
        ".vol1.egg",
        ".7z.001",
        ".zip.001",
    ] {
        if lower.ends_with(ext) && name.len() > ext.len() {
            return name[..name.len() - ext.len()].to_owned();
        }
    }
    path.file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

pub(crate) fn clean(raw: &str) -> Result<String> {
    ensure!(
        !raw.starts_with(['/', '\\']),
        "절대 경로를 거부했습니다. {raw:?}"
    );
    let mut name = String::with_capacity(raw.len());
    for part in raw.split(['/', '\\']) {
        if part.is_empty() || part == "." {
            continue;
        }
        ensure!(
            part != ".."
                && !part.ends_with([' ', '.'])
                && part.encode_utf16().count() <= 255
                && !part.chars().any(|ch| ch.is_control()
                    || "<>:\"|?*".contains(ch)
                    || ('\u{202a}'..='\u{202e}').contains(&ch)),
            "안전하게 저장할 수 없는 이름입니다. {raw:?}"
        );
        let base = part
            .split_once('.')
            .map_or(part, |(stem, _)| stem)
            .trim_end()
            .to_ascii_uppercase();
        let port = base
            .strip_prefix("COM")
            .or_else(|| base.strip_prefix("LPT"));
        ensure!(
            !matches!(
                base.as_str(),
                "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
            ) && !port.is_some_and(|v| v.chars().count() == 1 && "0123456789¹²³".contains(v)),
            "Windows 예약 이름입니다. {part}"
        );
        if !name.is_empty() {
            name.push('/');
        }
        name.push_str(part);
    }
    ensure!(!name.is_empty(), "경로가 비어 있습니다.");
    Ok(name)
}

pub(crate) fn validate<'a>(
    entries: impl IntoIterator<Item = &'a Entry>,
    progress: &Progress,
) -> Result<u64> {
    let entries = entries.into_iter();
    let mut keys = Vec::new();
    reserve_items(&mut keys, entries.size_hint().0)?;
    let mut total = 0u64;
    for e in entries {
        progress.check()?;
        total = add_size(total, e.size)?;
        // 끝에 '/'를 붙여 부모와 하위 경로가 연달아 정렬되게 한다.
        let mut key = e.name.to_lowercase();
        key.push('/');
        reserve_items(&mut keys, 1)?;
        keys.push((key, e.dir));
    }
    progress.check()?;
    keys.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    for pair in keys.windows(2) {
        progress.check()?;
        let (name, dir) = &pair[0];
        let next = &pair[1].0;
        if next.starts_with(name) {
            let path = name.trim_end_matches('/');
            ensure!(name != next, "같은 경로의 항목이 여러 개입니다. {path}");
            ensure!(*dir, "파일과 폴더 경로가 충돌합니다. {path}");
        }
    }
    Ok(total)
}

pub(crate) fn ensure_regular(path: &Path) -> Result<std::fs::Metadata> {
    let m = path.symlink_metadata()?;
    ensure!(
        !m.file_type().is_symlink() && (m.is_dir() || m.is_file()),
        "링크나 특수 파일은 지원하지 않습니다. {}",
        path.display()
    );
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        ensure!(
            m.file_attributes() & 0x400 == 0,
            "재분석 지점은 지원하지 않습니다. {}",
            path.display()
        );
    }
    Ok(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sizes(sizes: &[u64]) -> Result<u64> {
        let entries: Vec<_> = sizes
            .iter()
            .enumerate()
            .map(|(i, &size)| Entry::new(&format!("{i}.bin"), false, size).unwrap())
            .collect();
        validate(&entries, &Progress::default())
    }

    #[test]
    fn no_fixed_total_limit_for_one_or_many_files() {
        const BOUNDARY: u64 = 128 << 30;
        assert_eq!(sizes(&[BOUNDARY]).unwrap(), BOUNDARY);
        assert_eq!(sizes(&[BOUNDARY + 1]).unwrap(), BOUNDARY + 1);
        assert_eq!(sizes(&[64 << 30, 64 << 30, 1]).unwrap(), BOUNDARY + 1);
        assert_eq!(sizes(&[1 << 40, 1 << 40]).unwrap(), 2 << 40);
    }

    #[test]
    fn total_size_never_wraps() {
        assert_eq!(sizes(&[u64::MAX - 1, 1]).unwrap(), u64::MAX);
        assert!(sizes(&[u64::MAX, 1]).is_err());
    }

    #[test]
    fn long_paths_still_check_every_component() {
        let prefix = "가/".repeat(4500);
        let expected = format!("{prefix}끝.txt");
        assert_eq!(clean(&expected.replace('/', "\\")).unwrap(), expected);
        for suffix in ["../끝.txt", "a/../../b", "nul.txt", "com2", "trailing."] {
            assert!(clean(&format!("{prefix}{suffix}")).is_err());
        }
    }

    #[test]
    fn file_parent_and_duplicate_detection_survive_sorting() {
        let mut entries = [
            Entry::new("a-b", false, 1).unwrap(),
            Entry::new("A/b", false, 1).unwrap(),
            Entry::new("a", false, 0).unwrap(),
        ];
        let p = Progress::default();
        assert!(validate(&entries, &p).is_err());
        entries[2].dir = true;
        assert_eq!(validate(&entries, &p).unwrap(), 2);
        entries[0].name = "a/B".into();
        assert!(validate(&entries, &p).is_err());
    }

    #[test]
    fn more_than_a_quarter_million_entries() {
        let entries: Vec<_> = (0..250_001)
            .map(|i| Entry::new(&format!("{i:06}.txt"), false, 1).unwrap())
            .collect();
        assert_eq!(validate(&entries, &Progress::default()).unwrap(), 250_001);
    }
}
