use crate::{Catalog, Entry, Format, Progress, format, paths, reserve_items};
use anyhow::{Context, Result, bail, ensure};
use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::{self, BufReader, BufWriter, Read, Write},
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};
use zip::{CompressionMethod, write::SimpleFileOptions};

pub struct PackOptions {
    pub format: Format,
    pub level: u8,
    pub password: String,
}

impl Default for PackOptions {
    fn default() -> Self {
        Self {
            format: Format::Zip,
            level: 6,
            password: String::new(),
        }
    }
}

pub struct ZipEdit<'a> {
    pub base: &'a Catalog,
    pub remove: &'a BTreeSet<usize>,
}

struct Input {
    entry: Entry,
    path: PathBuf,
}

fn inputs(paths: &[PathBuf], p: &Progress) -> Result<Vec<Input>> {
    let mut files = Vec::new();
    for start in paths {
        let path = if start.file_name().is_none() {
            start.canonicalize()?
        } else {
            start.clone()
        };
        let parent = path
            .parent()
            .context("드라이브 전체는 압축할 수 없습니다.")?;
        for row in walkdir::WalkDir::new(&path)
            .follow_links(false)
            .follow_root_links(false)
            .sort_by_file_name()
        {
            p.check()?;
            let row = row?;
            let m = paths::ensure_regular(row.path())?;
            let rel = row
                .path()
                .strip_prefix(parent)?
                .to_str()
                .context("유니코드로 읽을 수 없는 파일 이름입니다.")?;
            #[cfg(unix)]
            ensure!(
                !rel.contains('\\'),
                "Windows 파일 이름으로 변환할 수 없습니다. {rel}"
            );
            let mut entry = Entry::new(rel, m.is_dir(), if m.is_dir() { 0 } else { m.len() })?;
            entry.modified = m.modified().ok();
            reserve_items(&mut files, 1)?;
            files.push(Input {
                entry,
                path: row.into_path(),
            });
        }
    }
    Ok(files)
}

struct Source<'a> {
    file: BufReader<File>,
    p: &'a Progress,
    left: u64,
}

impl<'a> Source<'a> {
    fn new(f: &Input, p: &'a Progress) -> Result<Self> {
        let m = paths::ensure_regular(&f.path)?;
        ensure!(
            m.is_file() && m.len() == f.entry.size,
            "원본 파일 크기가 바뀌었습니다. {}",
            f.entry.name
        );
        let file = BufReader::with_capacity(
            crate::IO_BUFFER_SIZE,
            File::open(&f.path).with_context(|| format!("읽기 실패 · {}", f.path.display()))?,
        );
        Ok(Self {
            file,
            p,
            left: m.len(),
        })
    }
}

impl Read for Source<'_> {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        self.p.check()?;
        let n = self.file.read(b)?;
        if !b.is_empty() && ((n == 0 && self.left > 0) || n as u64 > self.left) {
            return Err(io::Error::other(
                "압축하는 동안 원본 파일 크기가 바뀌었습니다.",
            ));
        }
        self.left -= n as u64;
        self.p.advance(n as u64);
        Ok(n)
    }
}

/// 새 파일에만 저장한다.
pub fn pack(
    dest: &Path,
    paths: &[PathBuf],
    opts: &PackOptions,
    edit: Option<ZipEdit<'_>>,
    p: &Progress,
) -> Result<()> {
    p.item("파일 목록 확인 중")?;
    ensure!(
        !dest.try_exists()?,
        "같은 이름의 파일이 있습니다. 다른 이름을 선택하세요."
    );
    ensure!(opts.level <= 9, "압축 수준은 0부터 9까지입니다.");
    ensure!(
        opts.password.is_empty() || opts.format.can_encrypt(),
        "암호는 ZIP과 7Z에서 지원합니다."
    );
    let files = inputs(paths, p)?;
    if let Some(edit) = &edit {
        ensure!(
            opts.format == Format::Zip && edit.base.format == Format::Zip,
            "ZIP 편집만 지원합니다."
        );
        ensure!(
            opts.password.is_empty(),
            "기존 항목을 복사할 때 새 암호를 지정할 수 없습니다."
        );
        ensure!(
            !edit.base.locked(),
            "암호가 걸린 ZIP을 편집하려면 먼저 풀어 주세요."
        );
    }
    let retained = edit.iter().flat_map(|edit| {
        edit.base
            .entries
            .iter()
            .enumerate()
            .filter(|(i, _)| !edit.remove.contains(i))
            .map(|(_, entry)| entry)
    });
    let mut entries = files
        .iter()
        .map(|input| &input.entry)
        .chain(retained)
        .peekable();
    ensure!(entries.peek().is_some(), "저장할 항목이 없습니다.");
    p.reset(paths::validate(entries, p)?);
    let parent = paths::parent_dir(dest);
    fs::create_dir_all(parent)?;
    let mut tmp = tempfile::Builder::new()
        .prefix(".bz64-")
        .tempfile_in(parent)?;
    match opts.format {
        Format::Zip => write_zip(tmp.as_file_mut(), &files, opts, edit, p)?,
        Format::Seven => write_seven(tmp.as_file_mut(), &files, opts, p)?,
        Format::TarGz => {
            let gz = flate2::write::GzEncoder::new(
                BufWriter::new(tmp.as_file_mut()),
                flate2::Compression::new(opts.level as u32),
            );
            write_tar(gz, &files, p)?.finish()?.flush()?;
        }
        Format::Tar => write_tar(BufWriter::new(tmp.as_file_mut()), &files, p)?.flush()?,
        _ => bail!("만들 수 없는 압축 형식입니다."),
    }
    p.check()?;
    tmp.as_file().sync_all()?;
    tmp.persist_noclobber(dest)
        .map_err(|e| e.error)
        .context("파일 저장 실패. 대상 경로와 중복 이름을 확인하세요.")?;
    Ok(())
}

// 압축 후 크기도 고려해 로컬 헤더에 ZIP64 공간을 예약한다.
fn needs_zip64(size: u64, deflate: bool, encrypted: bool) -> bool {
    const ZIP32_MARKER: u64 = u32::MAX as u64;
    if size >= ZIP32_MARKER {
        return true;
    }
    // zlib-rs의 출력 상한은 리터럴당 9비트와 여유분 16바이트로 추산한다.
    let bound = if deflate {
        size + size.div_ceil(8) + 16
    } else {
        size
    };
    // AES-256은 솔트 16바이트, 검증값 2바이트, 인증 태그 10바이트를 더한다.
    let overhead = if encrypted { 28 } else { 0 };
    bound + overhead >= ZIP32_MARKER
}

fn write_zip(
    out: &mut File,
    files: &[Input],
    opts: &PackOptions,
    edit: Option<ZipEdit<'_>>,
    p: &Progress,
) -> Result<()> {
    let mut z = zip::ZipWriter::new(BufWriter::with_capacity(crate::IO_BUFFER_SIZE, out));
    if let Some(edit) = edit {
        let reader = format::reopen(edit.base, "", p)?;
        let format::Reader::Zip(mut input, indices) = reader else {
            bail!("ZIP 파일이 아닙니다.")
        };
        for (i, e) in edit.base.entries.iter().enumerate() {
            if edit.remove.contains(&i) {
                continue;
            }
            p.item(&e.name)?;
            let name = if e.dir {
                format!("{}/", e.name)
            } else {
                e.name.clone()
            };
            z.raw_copy_file_rename(input.by_index_raw(indices[i])?, name)?;
            p.advance(e.size);
        }
    }
    for f in files {
        let e = &f.entry;
        p.item(&e.name)?;
        let mut opt = SimpleFileOptions::default().large_file(needs_zip64(
            e.size,
            opts.level != 0,
            !opts.password.is_empty(),
        ));
        if let Some(dt) = e.modified.and_then(crate::local_time)
            && let Ok(ztime) =
                zip::DateTime::try_from(time::PrimitiveDateTime::new(dt.date(), dt.time()))
        {
            opt = opt.last_modified_time(ztime);
        }
        if e.dir {
            z.add_directory(format!("{}/", e.name), opt)?;
        } else {
            opt = if opts.level == 0 {
                opt.compression_method(CompressionMethod::Stored)
            } else {
                opt.compression_method(CompressionMethod::Deflated)
                    .compression_level(Some(opts.level as i64))
            };
            if !opts.password.is_empty() {
                opt = opt.with_aes_encryption(zip::AesMode::Aes256, &opts.password);
            }
            z.start_file(&e.name, opt)?;
            io::copy(&mut Source::new(f, p)?, &mut z)?;
        }
    }
    z.finish()?.flush()?;
    Ok(())
}

fn write_seven(out: &mut File, files: &[Input], opts: &PackOptions, p: &Progress) -> Result<()> {
    use sevenz_rust2::{
        ArchiveEntry, ArchiveWriter, EncoderConfiguration,
        encoder_options::{AesEncoderOptions, Lzma2Options},
    };
    let mut z = ArchiveWriter::new(BufWriter::with_capacity(crate::IO_BUFFER_SIZE, out))?;
    let mut methods: Vec<EncoderConfiguration> = Vec::new();
    if !opts.password.is_empty() {
        methods.push(AesEncoderOptions::new(opts.password.as_str().into()).into());
    }
    methods.push(Lzma2Options::from_level(opts.level.clamp(1, 7) as u32).into());
    z.set_content_methods(methods);
    for f in files {
        let e = &f.entry;
        p.item(&e.name)?;
        let meta = ArchiveEntry::from_path(&f.path, e.name.clone());
        let source = if e.dir {
            None
        } else {
            Some(Source::new(f, p)?)
        };
        z.push_archive_entry(meta, source)?;
    }
    z.finish()?.flush()?;
    Ok(())
}

fn write_tar<W: Write>(out: W, files: &[Input], p: &Progress) -> Result<W> {
    let mut tar = tar::Builder::new(out);
    for f in files {
        let e = &f.entry;
        p.item(&e.name)?;
        let mut h = tar::Header::new_gnu();
        h.set_size(e.size);
        h.set_mtime(
            e.modified
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_secs()),
        );
        if e.dir {
            h.set_mode(0o755);
            h.set_entry_type(tar::EntryType::Directory);
            h.set_cksum();
            tar.append_data(&mut h, &e.name, io::empty())?;
        } else {
            h.set_mode(0o644);
            h.set_entry_type(tar::EntryType::Regular);
            h.set_cksum();
            tar.append_data(&mut h, &e.name, Source::new(f, p)?)?;
        }
    }
    Ok(tar.into_inner()?)
}

#[cfg(test)]
mod tests {
    use super::needs_zip64;

    #[test]
    fn zip64_accounts_for_the_encoded_size() {
        let near = (4_u64 << 30) - (128 << 10);
        assert!(needs_zip64(near, true, false));
        assert!(!needs_zip64(near, false, false));
        assert!(!needs_zip64(1 << 30, true, true));
        assert!(!needs_zip64(u32::MAX as u64 - 29, false, true));
        assert!(needs_zip64(u32::MAX as u64 - 28, false, true));
        assert!(needs_zip64(u32::MAX as u64, false, false));
        assert!(needs_zip64(u64::MAX, true, true));
    }
}
