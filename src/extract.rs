use crate::{
    Catalog, PREVIEW_LIMIT, Progress,
    format::{self, Reader},
    paths,
};
use anyhow::{Context, Result, ensure};
use std::{
    collections::{BTreeSet, HashMap},
    fs::{self, File},
    io::{self, BufWriter, Write},
    path::{Path, PathBuf},
};

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Destination {
    /// 단일 최상위 폴더가 없을 때만 폴더를 추가한다.
    #[default]
    Smart,
    Here,
    Folder,
}

#[derive(Debug)]
pub struct Extracted {
    pub folder: PathBuf,
    pub created: Vec<PathBuf>,
    pub files: usize,
    pub renamed: bool,
}

#[cfg(windows)]
fn available_space(path: &Path) -> Option<u64> {
    use std::{os::windows::ffi::OsStrExt, ptr::null_mut};
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let dir: Vec<_> = std::path::absolute(path)
        .ok()?
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect();
    let mut bytes = 0;
    // SAFETY: dir은 NUL로 끝나며 bytes는 쓰기 가능한 u64다.
    let ok = unsafe { GetDiskFreeSpaceExW(dir.as_ptr(), &mut bytes, null_mut(), null_mut()) };
    (ok != 0).then_some(bytes)
}

#[cfg(unix)]
fn available_space(path: &Path) -> Option<u64> {
    use std::{ffi::CString, mem::MaybeUninit, os::unix::ffi::OsStrExt};
    let path = CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut stats = MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: path는 유효한 C 문자열이고 stats는 출력 버퍼다.
    if unsafe { libc::statvfs(path.as_ptr(), stats.as_mut_ptr()) } != 0 {
        return None;
    }
    // SAFETY: statvfs가 성공해 stats가 초기화됐다.
    let stats = unsafe { stats.assume_init() };
    let block = if stats.f_frsize == 0 {
        stats.f_bsize
    } else {
        stats.f_frsize
    };
    u64::try_from(u128::from(stats.f_bavail) * u128::from(block)).ok()
}

#[cfg(not(any(windows, unix)))]
fn available_space(_: &Path) -> Option<u64> {
    None
}

fn check_space(total: u64, available: Option<u64>) -> Result<()> {
    if let Some(bytes) = available {
        ensure!(
            total <= bytes,
            "풀 공간이 부족합니다. 필요한 공간 {} · 사용 가능한 공간 {}. 다른 드라이브를 선택하거나 일부 파일만 풀어 주세요.",
            crate::human(total),
            crate::human(bytes)
        );
    }
    Ok(())
}

struct Meter<'a> {
    out: &'a mut dyn Write,
    left: u64,
    progress: &'a Progress,
    crc: crc32fast::Hasher,
}

impl Write for Meter<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.progress.check()?;
        if buf.len() as u64 > self.left {
            return Err(io::Error::other("헤더에 표시된 크기보다 데이터가 큽니다."));
        }
        let n = self.out.write(buf)?;
        self.progress.advance(n as u64);
        self.left -= n as u64;
        self.crc.update(&buf[..n]);
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.out.flush()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SelectionInfo {
    pub total: u64,
    pub files: usize,
    pub locked: bool,
    pub single_folder: bool,
}

#[derive(Clone, Copy)]
struct Selection<'a> {
    catalog: &'a Catalog,
    subset: Option<&'a BTreeSet<usize>>,
}

impl Catalog {
    pub fn selection_info(&self, subset: Option<&BTreeSet<usize>>) -> Result<SelectionInfo> {
        Selection::new(self, subset)?.info(None)
    }
}

impl<'a> Selection<'a> {
    fn new(catalog: &'a Catalog, subset: Option<&'a BTreeSet<usize>>) -> Result<Self> {
        let selection = Self { catalog, subset };
        ensure!(
            selection.indices().next().is_some(),
            "선택된 항목이 없습니다."
        );
        if let Some(last) = subset.and_then(BTreeSet::last) {
            ensure!(*last < catalog.entries.len(), "목록에 없는 항목입니다.");
        }
        Ok(selection)
    }

    fn indices(self) -> impl Iterator<Item = usize> + 'a {
        let end = if self.subset.is_some() {
            0
        } else {
            self.catalog.entries.len()
        };
        (0..end).chain(self.subset.into_iter().flatten().copied())
    }

    fn contains(self, index: usize) -> bool {
        index < self.catalog.entries.len() && self.subset.is_none_or(|set| set.contains(&index))
    }

    fn info(self, progress: Option<&Progress>) -> Result<SelectionInfo> {
        let entries = &self.catalog.entries;
        let first = self.subset.and_then(BTreeSet::first).copied().unwrap_or(0);
        let root = entries[first].root();
        let mut info = SelectionInfo {
            total: 0,
            files: 0,
            locked: false,
            single_folder: true,
        };
        for index in self.indices() {
            if let Some(progress) = progress {
                progress.check()?;
            }
            let entry = &entries[index];
            if info.single_folder {
                info.single_folder =
                    (entry.dir || entry.name.contains('/')) && entry.root() == root;
            }
            if !entry.dir {
                info.total = crate::add_size(info.total, entry.size)?;
                info.files += 1;
                info.locked |= entry.locked;
            }
        }
        Ok(info)
    }
}

// 임시 폴더 안에서만 비재귀적으로 경로를 만든다.
fn staged_dir(path: &Path, progress: &Progress) -> Result<()> {
    let mut missing = Vec::new();
    for part in path.ancestors() {
        progress.check()?;
        if part.try_exists()? {
            ensure!(
                part.is_dir(),
                "폴더 경로와 파일이 겹칩니다. {}",
                part.display()
            );
            break;
        }
        missing.push(part);
    }
    for part in missing.into_iter().rev() {
        progress.check()?;
        fs::create_dir(part)
            .with_context(|| format!("폴더를 만들 수 없습니다. {}", part.display()))?;
    }
    Ok(())
}

enum Target<'a> {
    Test,
    Preview(&'a mut Vec<u8>),
    Directory(&'a Path),
}

struct Output<'a> {
    wanted: Selection<'a>,
    target: Target<'a>,
    progress: &'a Progress,
    done: usize,
}

impl<'a> Output<'a> {
    fn new(wanted: Selection<'a>, target: Target<'a>, progress: &'a Progress) -> Self {
        Self {
            wanted,
            target,
            progress,
            done: 0,
        }
    }

    fn write_selected(
        &mut self,
        mut write: impl FnMut(usize, &mut dyn Write) -> Result<()>,
    ) -> Result<()> {
        for index in self.wanted.indices() {
            self.write_entry(index, |out| write(index, out))?;
        }
        Ok(())
    }

    fn copy_stream(&mut self, index: usize, stream: &mut dyn io::Read) -> Result<()> {
        if !self.wanted.contains(index) {
            self.progress.check()?;
            return Ok(());
        }
        self.write_entry(index, |out| {
            io::copy(stream, out)?;
            Ok(())
        })
    }

    fn write_entry(
        &mut self,
        index: usize,
        write: impl FnOnce(&mut dyn Write) -> Result<()>,
    ) -> Result<()> {
        self.progress.check()?;
        let entry = &self.wanted.catalog.entries[index];
        if entry.dir {
            return Ok(());
        }
        self.progress.item(&entry.name)?;
        let mut file;
        let mut stored = None;
        let mut sink = io::sink();
        let out: &mut dyn Write = match &mut self.target {
            Target::Test => &mut sink,
            Target::Preview(buffer) => *buffer,
            Target::Directory(root) => {
                let path = root.join(&entry.name);
                staged_dir(paths::parent_dir(&path), self.progress)?;
                let handle = File::create_new(&path)
                    .with_context(|| format!("파일을 만들 수 없습니다. {}", entry.name))?;
                stored = Some(path);
                file = BufWriter::with_capacity(crate::IO_BUFFER_SIZE, handle);
                &mut file
            }
        };
        let mut meter = Meter {
            out,
            left: entry.size,
            progress: self.progress,
            crc: crc32fast::Hasher::new(),
        };
        write(&mut meter).with_context(|| format!("데이터 읽기 실패 · {}", entry.name))?;
        meter.flush()?;
        ensure!(meter.left == 0, "데이터 길이 불일치 · {}", entry.name);
        if let Some(crc) = entry.crc {
            ensure!(
                meter.crc.finalize() == crc,
                "CRC-32 불일치 · {}",
                entry.name
            );
        }
        if let (Some(path), Some(modified)) = (stored, entry.modified) {
            let _ = fs::set_times(path, fs::FileTimes::new().set_modified(modified));
        }
        self.done += 1;
        Ok(())
    }

    fn run(mut self, pw: &str) -> Result<SelectionInfo> {
        let info = self.wanted.info(Some(self.progress))?;
        let catalog = self.wanted.catalog;
        let reader = format::reopen(catalog, pw, self.progress)?;
        ensure!(!info.locked || !pw.is_empty(), "암호가 필요합니다.");
        if let Target::Directory(root) = self.target {
            check_space(info.total, available_space(root))?;
            for index in self.wanted.indices() {
                self.progress.check()?;
                let entry = &catalog.entries[index];
                if entry.dir {
                    staged_dir(&root.join(&entry.name), self.progress)?;
                }
            }
        }
        self.progress.reset(info.total);
        self.read(reader, pw)?;
        ensure!(self.done == info.files, "압축 파일 일부가 누락되었습니다.");
        self.progress.check()?;
        Ok(info)
    }

    fn read(&mut self, reader: Reader, pw: &str) -> Result<()> {
        let catalog = self.wanted.catalog;
        match reader {
            Reader::Zip(mut archive, indices) => self.write_selected(|i, out| {
                let mut file = if catalog.entries[i].locked {
                    archive
                        .by_index_decrypt(indices[i], pw.as_bytes())
                        .context("ZIP 암호를 확인하세요.")?
                } else {
                    archive.by_index(indices[i])?
                };
                io::copy(&mut file, out)?;
                Ok(())
            }),
            Reader::Rar(mut archive) => self.write_selected(|i, mut out| {
                archive.by_index(i)?.copy_to(&mut out)?;
                Ok(())
            }),
            Reader::Egg(mut archive) => self.write_selected(|i, mut out| {
                archive.extract_to(i, &mut out, (!pw.is_empty()).then_some(pw))?;
                Ok(())
            }),
            Reader::Alz(mut archive) => self.write_selected(|i, out| archive.write(i, out, pw)),
            Reader::Seven(mut archive) => {
                // 7Z는 해제 순서가 달라질 수 있어 이름별로 한 번씩 처리한다.
                let mut indices = HashMap::new();
                indices
                    .try_reserve(catalog.entries.len())
                    .context("7Z 목록을 저장할 메모리가 부족합니다.")?;
                for (index, entry) in catalog.entries.iter().enumerate() {
                    self.progress.check()?;
                    indices.insert(entry.name.as_str(), index);
                }
                let mut extract = |name: &str, stream: &mut dyn io::Read| -> Result<bool> {
                    let name = paths::clean(name)?;
                    let index = indices
                        .remove(name.as_str())
                        .context("중복되거나 알 수 없는 7Z 항목")?;
                    self.copy_stream(index, stream)?;
                    Ok(true)
                };
                archive.for_each_entries(|entry, stream| {
                    extract(&entry.name, stream)
                        .map_err(|e| sevenz_rust2::Error::Other(format!("{e:#}").into()))
                })?;
                Ok(())
            }
            Reader::Tar(file) => {
                let mut index = 0;
                format::visit_tar(
                    catalog.format,
                    file,
                    catalog.encoding,
                    self.progress,
                    |entry, stream| {
                        ensure!(
                            catalog.entries.get(index) == Some(&entry),
                            "TAR 목록이 바뀌었습니다."
                        );
                        self.copy_stream(index, stream)?;
                        index += 1;
                        Ok(())
                    },
                )?;
                ensure!(index == catalog.entries.len(), "TAR 목록이 바뀌었습니다.");
                Ok(())
            }
            Reader::Single(file) => self.copy_stream(0, &mut catalog.format.stream(file)?),
        }
    }
}

pub fn test(c: &Catalog, pw: &str, p: &Progress) -> Result<()> {
    let wanted = Selection::new(c, None)?;
    Output::new(wanted, Target::Test, p).run(pw).map(|_| ())
}

pub fn preview(c: &Catalog, i: usize, pw: &str, p: &Progress) -> Result<Vec<u8>> {
    let e = c.entries.get(i).context("항목을 찾을 수 없습니다.")?;
    ensure!(
        !e.dir && e.size <= PREVIEW_LIMIT,
        "8MB 이하의 일반 파일만 미리 볼 수 있습니다."
    );
    let mut buf = Vec::with_capacity(e.size as usize);
    let subset = BTreeSet::from([i]);
    let wanted = Selection::new(c, Some(&subset))?;
    Output::new(wanted, Target::Preview(&mut buf), p).run(pw)?;
    Ok(buf)
}

pub fn extract(
    c: &Catalog,
    dest: &Path,
    mode: Destination,
    selection: Option<&BTreeSet<usize>>,
    pw: &str,
    p: &Progress,
) -> Result<Extracted> {
    p.check()?;
    let wanted = Selection::new(c, selection)?;
    fs::create_dir_all(dest)
        .with_context(|| format!("폴더를 만들 수 없습니다. {}", dest.display()))?;
    paths::ensure_regular(dest)?;
    let stage = tempfile::Builder::new().prefix(".bz64-").tempdir_in(dest)?;
    let data = stage.path().join("contents");
    fs::create_dir(&data)?;
    let info = Output::new(wanted, Target::Directory(&data), p).run(pw)?;
    let wrap = mode == Destination::Folder || (mode == Destination::Smart && !info.single_folder);
    p.item("파일 정리 중")?;
    let mut roots = if wrap {
        let stem =
            paths::clean(&paths::archive_stem(&c.path)).unwrap_or_else(|_| "압축 해제".into());
        vec![(data, dest.join(stem))]
    } else {
        fs::read_dir(&data)?
            .map(|item| item.map(|f| (f.path(), dest.join(f.file_name()))))
            .collect::<io::Result<Vec<_>>>()?
    };
    roots.sort();
    let mut moved: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut renamed = false;
    for (from, to) in roots {
        match publish(&from, &to) {
            Ok(path) => {
                renamed |= path != to;
                moved.push((from, path));
            }
            Err(e) => {
                for (a, b) in moved.iter().rev() {
                    let _ = no_replace(b, a);
                }
                return Err(e)
                    .with_context(|| format!("풀어낸 항목을 옮길 수 없습니다. {}", to.display()));
            }
        }
    }
    let created: Vec<_> = moved.into_iter().map(|(_, dest)| dest).collect();
    let folder = if created.len() == 1 && created[0].is_dir() {
        created[0].clone()
    } else {
        dest.to_owned()
    };
    Ok(Extracted {
        folder,
        created,
        files: info.files,
        renamed,
    })
}

fn publish(from: &Path, to: &Path) -> io::Result<PathBuf> {
    let (stem, ext) = if from.is_file() {
        (
            to.file_stem().unwrap_or_default(),
            to.extension()
                .map(|s| format!(".{}", s.to_string_lossy()))
                .unwrap_or_default(),
        )
    } else {
        (to.file_name().unwrap_or_default(), String::new())
    };
    for n in 1..=10000 {
        let path = if n == 1 {
            to.to_owned()
        } else {
            to.with_file_name(format!("{} ({n}){ext}", stem.to_string_lossy()))
        };
        match no_replace(from, &path) {
            Ok(()) => return Ok(path),
            Err(e)
                if e.kind() == io::ErrorKind::AlreadyExists || path.symlink_metadata().is_ok() =>
            {
                continue;
            }
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "같은 이름이 너무 많습니다.",
    ))
}

#[cfg(windows)]
fn no_replace(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    let wide = |p: &Path| {
        p.as_os_str()
            .encode_wide()
            .chain(Some(0))
            .collect::<Vec<_>>()
    };
    let (a, b) = (wide(from), wide(to));
    // SAFETY: 두 UTF-16 경로는 NUL로 끝나며 호출 중 유효하다.
    if unsafe { windows_sys::Win32::Storage::FileSystem::MoveFileExW(a.as_ptr(), b.as_ptr(), 0) }
        == 0
    {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn no_replace(from: &Path, to: &Path) -> io::Result<()> {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    let a = CString::new(from.as_os_str().as_bytes())?;
    let b = CString::new(to.as_os_str().as_bytes())?;
    // SAFETY: 두 CString은 이름 변경이 끝날 때까지 유효하다.
    #[cfg(target_os = "macos")]
    let rc = unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), libc::RENAME_EXCL) };
    #[cfg(target_os = "linux")]
    let rc = unsafe {
        libc::renameat2(
            libc::AT_FDCWD,
            a.as_ptr(),
            libc::AT_FDCWD,
            b.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    if rc == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extraction_checks_available_bytes_without_an_archive_limit() {
        let needed = (129 << 30) + 257;
        assert!(check_space(needed, Some(needed)).is_ok());
        assert!(check_space(needed, Some(needed - 1)).is_err());
        assert!(check_space(needed, None).is_ok());
        assert!(check_space(0, Some(0)).is_ok());
    }

    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    #[test]
    fn reads_space_for_staging_directory() {
        let stage = tempfile::tempdir().unwrap();
        let space = available_space(stage.path()).unwrap();
        assert!(space < u64::MAX);
    }
}
