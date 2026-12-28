use crate::{Catalog, Entry, Progress, add_size, alz::Alz, paths, reserve_items, volumes::Volumes};
use anyhow::{Context, Result, bail, ensure};
use std::{
    borrow::Cow,
    fs::File,
    io::{BufReader, Read, Seek},
    path::Path,
    time::{Duration, UNIX_EPOCH},
};

pub const EXTENSIONS: &[&str] = &[
    "zip", "7z", "rar", "alz", "egg", "tar", "tgz", "tbz2", "tbz", "txz", "gz", "bz2", "xz", "jar",
    "war", "apk", "epub", "cbz", "cbr", "zipx", "001",
];
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub enum Encoding {
    #[default]
    Auto,
    Korean,
    Standard,
}

impl Encoding {
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "자동",
            Self::Korean => "한국어 (CP949)",
            Self::Standard => "ZIP 기본값",
        }
    }

    fn decode<'a>(self, raw: &'a [u8], standard: Option<Cow<'a, str>>) -> Result<Cow<'a, str>> {
        if self == Self::Standard
            && let Some(name) = standard
        {
            return Ok(name);
        }
        if self != Self::Korean
            && let Ok(name) = std::str::from_utf8(raw)
        {
            return Ok(Cow::Borrowed(name));
        }
        let (name, _, invalid) = encoding_rs::EUC_KR.decode(raw);
        if !invalid {
            return Ok(name);
        }
        if let Some(fallback) = standard {
            return Ok(fallback);
        }
        Ok(Cow::Borrowed(
            std::str::from_utf8(raw).context("파일 이름을 읽을 수 없습니다.")?,
        ))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Zip,
    Seven,
    Rar,
    Egg,
    Alz,
    Tar,
    TarGz,
    TarBz,
    TarXz,
    Gz,
    Bz,
    Xz,
}

impl Format {
    pub const WRITABLE: [Self; 4] = [Self::Zip, Self::Seven, Self::TarGz, Self::Tar];

    pub fn label(self) -> &'static str {
        match self {
            Self::Zip => "ZIP",
            Self::Seven => "7Z",
            Self::Rar => "RAR",
            Self::Egg => "EGG",
            Self::Alz => "ALZ",
            Self::Tar => "TAR",
            Self::TarGz => "TAR.GZ",
            Self::TarBz => "TAR.BZ2",
            Self::TarXz => "TAR.XZ",
            Self::Gz => "GZ",
            Self::Bz => "BZ2",
            Self::Xz => "XZ",
        }
    }

    pub fn can_encrypt(self) -> bool {
        matches!(self, Self::Zip | Self::Seven)
    }

    pub fn for_output(path: &Path) -> Option<Self> {
        let name = path.file_name()?.to_string_lossy();
        if Self::has_extension(&name, "tgz") {
            return Some(Self::TarGz);
        }
        Self::WRITABLE
            .into_iter()
            .find(|format| format.matches_name(&name))
    }

    pub fn matches_name(self, name: &str) -> bool {
        Self::has_extension(name, self.label())
    }

    fn has_extension(name: &str, ext: &str) -> bool {
        let start = name.len().saturating_sub(ext.len() + 1);
        name.get(start..)
            .and_then(|suffix| suffix.strip_prefix('.'))
            .is_some_and(|suffix| suffix.eq_ignore_ascii_case(ext))
    }

    fn detect(file: &mut File, path: &Path) -> Result<Self> {
        let mut data = [0u8; 512];
        let n = file.read(&mut data)?;
        file.rewind()?;
        let b = &data[..n];
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase();
        let ext = path
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase();
        Ok(if b.starts_with(b"PK") {
            Self::Zip
        } else if b.starts_with(b"7z\xBC\xAF\x27\x1C") {
            Self::Seven
        } else if b.starts_with(b"Rar!\x1a\x07") {
            Self::Rar
        } else if b.starts_with(b"ALZ\x01") {
            Self::Alz
        } else if b.starts_with(b"EGGA") {
            Self::Egg
        } else if b.starts_with(&[31, 139]) {
            if name.ends_with(".tar.gz") || ext == "tgz" {
                Self::TarGz
            } else {
                Self::Gz
            }
        } else if b.starts_with(b"BZh") {
            if name.ends_with(".tar.bz2") || matches!(&*ext, "tbz2" | "tbz") {
                Self::TarBz
            } else {
                Self::Bz
            }
        } else if b.starts_with(b"\xfd7zXZ\0") {
            if name.ends_with(".tar.xz") || ext == "txz" {
                Self::TarXz
            } else {
                Self::Xz
            }
        } else if b.get(257..262) == Some(b"ustar") || ext == "tar" {
            Self::Tar
        } else if matches!(
            &*ext,
            "zip" | "zipx" | "epub" | "jar" | "cbz" | "apk" | "war"
        ) {
            Self::Zip
        } else {
            bail!("지원하지 않는 압축 형식이거나 파일 머리글이 손상되었습니다.")
        })
    }

    pub(crate) fn stream(self, mut f: File) -> Result<Box<dyn Read>> {
        f.rewind()?;
        let br = BufReader::with_capacity(crate::IO_BUFFER_SIZE, f);
        Ok(match self {
            Self::Gz | Self::TarGz => Box::new(flate2::read::MultiGzDecoder::new(br)),
            Self::Bz | Self::TarBz => Box::new(bzip2::read::MultiBzDecoder::new(br)),
            Self::Xz | Self::TarXz => {
                Box::new(lzma_rust2::XzReader::new_mem_limit(br, true, 256 * 1024))
            }
            _ => Box::new(br),
        })
    }
}

pub(crate) enum Reader {
    Zip(zip::ZipArchive<BufReader<Volumes>>, Vec<usize>),
    Seven(Box<sevenz_rust2::ArchiveReader<BufReader<Volumes>>>),
    Rar(Box<unrar_rs::RarArchive>),
    Egg(Box<unegg::EggArchive<BufReader<Volumes>>>),
    Alz(Alz),
    Tar(File),
    Single(File),
}

pub fn catalog(path: &Path, enc: Encoding, pw: &str, progress: &Progress) -> Result<Catalog> {
    Ok(open(path, enc, pw, progress)?.0)
}

pub(crate) fn reopen(catalog: &Catalog, password: &str, progress: &Progress) -> Result<Reader> {
    let (current, reader) = open(&catalog.path, catalog.encoding, password, progress)?;
    ensure!(
        &current == catalog,
        "압축 파일이 바뀌었습니다. 다시 열어 주세요."
    );
    Ok(reader)
}

fn open(path: &Path, enc: Encoding, pw: &str, progress: &Progress) -> Result<(Catalog, Reader)> {
    progress.item("압축 파일 목록 읽는 중")?;
    let mut file =
        File::open(path).with_context(|| format!("파일을 열 수 없습니다. {}", path.display()))?;
    let metadata = file.metadata()?;
    ensure!(metadata.is_file(), "압축 파일을 선택하세요.");
    let format = Format::detect(&mut file, path)?;
    let mut packed = metadata.len();
    let mut entries = Vec::new();
    let reader = match format {
        Format::Zip | Format::Seven => {
            let volumes = Volumes::numbered(path, file, progress)?;
            packed = volumes.packed;
            if format == Format::Zip {
                open_zip(volumes, enc, &mut entries, progress)?
            } else {
                open_seven(volumes, pw, &mut entries, progress)?
            }
        }
        Format::Rar => open_rar(file, pw, &mut entries, progress)?,
        Format::Egg => {
            let volumes = Volumes::egg(path, file, progress)?;
            packed = volumes.packed;
            open_egg(volumes, &mut entries, progress)?
        }
        Format::Alz => {
            let volumes = Volumes::alz(path, file, progress)?;
            packed = volumes.packed;
            Reader::Alz(Alz::open(path, volumes, &mut entries, progress)?)
        }
        Format::Tar | Format::TarGz | Format::TarBz | Format::TarXz => {
            visit_tar(format, file.try_clone()?, enc, progress, |e, _| {
                reserve_items(&mut entries, 1)?;
                entries.push(e);
                Ok(())
            })?;
            Reader::Tar(file)
        }
        Format::Gz | Format::Bz | Format::Xz => {
            let mut stream = format.stream(file.try_clone()?)?;
            let mut buf = vec![0; crate::IO_BUFFER_SIZE];
            let mut n = 0;
            loop {
                progress.check()?;
                let len = stream.read(&mut buf)?;
                if len == 0 {
                    break;
                }
                n = add_size(n, len as u64)?;
            }
            let mut e = Entry::new(&paths::archive_stem(path), false, n)?;
            e.packed = Some(metadata.len());
            entries.push(e);
            Reader::Single(file)
        }
    };
    let total = paths::validate(&entries, progress)?;
    let c = Catalog {
        path: path.to_owned(),
        entries,
        format,
        total,
        packed,
        modified: metadata.modified().ok(),
        encoding: enc,
    };
    Ok((c, reader))
}

fn open_zip(
    volumes: Volumes,
    enc: Encoding,
    entries: &mut Vec<Entry>,
    progress: &Progress,
) -> Result<Reader> {
    let reader =
        zip::ZipArchive::new(BufReader::new(volumes)).context("ZIP 목록을 읽지 못했습니다.")?;
    let mut indices = Vec::new();
    reserve_items(entries, reader.len())?;
    reserve_items(&mut indices, reader.len())?;
    for i in 0..reader.len() {
        progress.check()?;
        let file = reader.by_index_data(i)?;
        ensure!(!file.is_symlink(), "ZIP의 심볼릭 링크는 풀 수 없습니다.");
        let name = if file.flags().as_u16() & 0x800 != 0 {
            file.name()?
        } else {
            enc.decode(file.name_raw(), file.name().ok())?
        };
        if file.is_dir() && is_root(&name) && file.size() == 0 {
            continue;
        }
        indices.push(i);
        let mut entry = Entry::new(&name, file.is_dir(), file.size())?;
        entry.packed = Some(file.compressed_size());
        entry.modified = file.last_modified().and_then(crate::from_dos);
        entry.locked = file.encrypted();
        if !file.encrypted() || file.crc32() != 0 {
            entry.crc = Some(file.crc32());
        }
        entries.push(entry);
    }
    Ok(Reader::Zip(reader, indices))
}

fn open_seven(
    volumes: Volumes,
    pw: &str,
    entries: &mut Vec<Entry>,
    progress: &Progress,
) -> Result<Reader> {
    let password = if pw.is_empty() {
        sevenz_rust2::Password::empty()
    } else {
        pw.into()
    };
    let reader = sevenz_rust2::ArchiveReader::new_with_memory_limit(
        BufReader::new(volumes),
        password,
        256 * 1024,
    )
    .context("7Z 열기 실패. 암호와 파일 상태를 확인하세요.")?;
    reserve_items(entries, reader.archive().files.len())?;
    for (i, item) in reader.archive().files.iter().enumerate() {
        progress.check()?;
        ensure!(
            !item.is_anti_item && item.windows_attributes & 0x400 == 0,
            "7Z 링크나 삭제 표식은 지원하지 않습니다."
        );
        let mut entry = Entry::new(&item.name, item.is_directory, item.size)?;
        if item.compressed_size > 0 {
            entry.packed = Some(item.compressed_size)
        }
        if item.has_last_modified_date {
            entry.modified = Some(item.last_modified_date.into());
        }
        if item.has_crc {
            entry.crc = Some(item.crc as u32)
        }
        entry.locked = reader.archive().is_file_encrypted(i);
        entries.push(entry);
    }
    Ok(Reader::Seven(Box::new(reader)))
}

fn open_rar(file: File, pw: &str, entries: &mut Vec<Entry>, progress: &Progress) -> Result<Reader> {
    let reader = if pw.is_empty() {
        unrar_rs::RarArchive::open(file)
    } else {
        unrar_rs::RarArchive::open_with_password(file, pw)
    }
    .context("RAR 열기 실패. 암호와 파일 상태를 확인하세요.")?;
    reserve_items(entries, reader.len())?;
    for item in reader.entries() {
        progress.check()?;
        ensure!(
            !item.is_symlink && !item.is_hardlink && !item.is_file_copy,
            "RAR 링크는 풀 수 없습니다."
        );
        let mut entry = Entry::new(
            &item.raw_name,
            item.is_directory,
            if item.is_directory {
                0
            } else {
                item.unpacked_size
                    .context("크기를 알 수 없는 RAR 항목입니다.")?
            },
        )?;
        entry.packed = Some(item.compressed_size);
        entry.modified = item.mtime;
        entry.locked = item.is_encrypted;
        if !item.data_hash_uses_mac {
            entry.crc = item.crc32
        }
        entries.push(entry);
    }
    Ok(Reader::Rar(Box::new(reader)))
}

fn open_egg(volumes: Volumes, entries: &mut Vec<Entry>, progress: &Progress) -> Result<Reader> {
    let reader = unegg::EggArchive::open(BufReader::new(volumes)).context("EGG 열기 실패")?;
    reserve_items(entries, reader.len())?;
    for item in reader.entries() {
        progress.check()?;
        let mut entry = Entry::new(&item.file_name, item.is_directory(), item.uncompressed_size)?;
        entry.packed = Some(item.compressed_size());
        entry.modified = item.modified_time();
        entry.locked = item.is_encrypted();
        entries.push(entry);
    }
    Ok(Reader::Egg(Box::new(reader)))
}

fn is_root(name: &str) -> bool {
    matches!(name, "." | "./" | ".\\")
}

struct Cancellable<'a> {
    stream: Box<dyn Read>,
    progress: &'a Progress,
}

impl Read for Cancellable<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.progress.check()?;
        self.stream.read(buf)
    }
}

pub(crate) fn visit_tar(
    format: Format,
    mut file: File,
    enc: Encoding,
    progress: &Progress,
    mut visit: impl FnMut(Entry, &mut dyn Read) -> Result<()>,
) -> Result<()> {
    fn scan<R: Read>(
        iter: tar::Entries<'_, R>,
        raw_len: Option<u64>,
        enc: Encoding,
        progress: &Progress,
        visit: &mut impl FnMut(Entry, &mut dyn Read) -> Result<()>,
    ) -> Result<()> {
        for item in iter {
            progress.check()?;
            let mut t = item?;
            let h = t.header();
            let kind = h.entry_type();
            ensure!(
                kind.is_file() || kind.is_dir(),
                "TAR 링크나 특수 파일은 풀 수 없습니다."
            );
            // EOF를 넘는 seek도 성공할 수 있어 항목 끝을 확인한다.
            if let Some(len) = raw_len {
                let padded = t
                    .size()
                    .checked_add(511)
                    .context("TAR 항목의 크기가 잘못되었습니다.")?
                    & !511;
                ensure!(
                    t.raw_file_position()
                        .checked_add(padded)
                        .is_some_and(|end| end <= len),
                    "TAR 항목의 데이터가 잘렸습니다."
                );
            }
            let raw_name = t.path_bytes();
            let name = enc.decode(&raw_name, None)?;
            if kind.is_dir() && is_root(&name) {
                continue;
            }
            let mut entry = Entry::new(&name, kind.is_dir(), t.size())?;
            entry.modified = h
                .mtime()
                .ok()
                .filter(|&v| v < 253402300800)
                .and_then(|v| UNIX_EPOCH.checked_add(Duration::from_secs(v)));
            visit(entry, &mut t)?;
        }
        Ok(())
    }

    if format == Format::Tar {
        let len = file.metadata()?.len();
        file.rewind()?;
        let mut archive = tar::Archive::new(BufReader::new(file));
        scan(
            archive.entries_with_seek()?,
            Some(len),
            enc,
            progress,
            &mut visit,
        )
    } else {
        let mut archive = tar::Archive::new(Cancellable {
            stream: format.stream(file)?,
            progress,
        });
        scan(archive.entries()?, None, enc, progress, &mut visit)
    }
}
