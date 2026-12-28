use crate::{Entry, Progress, reserve_items, volumes::Volumes};
use anyhow::{Context, Result, ensure};
use std::{
    fs::File,
    io::{BufReader, Read, Seek, SeekFrom, Write},
    path::Path,
};

pub struct Alz {
    archive: unalz::AlzArchive,
    standard: Option<File>,
}

impl Alz {
    pub fn open(
        path: &Path,
        volumes: Volumes,
        entries: &mut Vec<Entry>,
        progress: &Progress,
    ) -> Result<Self> {
        let single = volumes.packed == path.metadata()?.len();
        let archive = unalz::AlzArchive::from_reader(BufReader::new(volumes))
            .context("ALZ 파일을 열 수 없습니다.")?;
        ensure!(
            !archive.is_truncated(),
            "ALZ 파일의 일부가 없습니다. 분할 파일을 모두 같은 곳에 두세요."
        );
        reserve_items(entries, archive.len())?;
        let mut standard = None;
        for item in archive.entries() {
            progress.check()?;
            let mut entry =
                Entry::new(&item.file_name, item.is_directory(), item.uncompressed_size)?;
            entry.packed = Some(item.compressed_size);
            entry.crc = Some(item.file_crc);
            entry.locked = item.is_encrypted();
            entry.modified = item.modified_time();
            if single
                && standard.is_none()
                && !entry.locked
                && item.compression_method == unalz::CompressionMethod::Bzip2
            {
                standard = Some(File::open(path)?);
            }
            entries.push(entry);
        }
        Ok(Self { archive, standard })
    }

    pub fn write(&mut self, i: usize, mut w: &mut dyn Write, pw: &str) -> Result<()> {
        let e = &self.archive.entries()[i];
        // BZh 헤더가 있는 스트림은 표준 bzip2로 푼다.
        if let Some(f) = &mut self.standard
            && !e.is_encrypted()
            && e.compression_method == unalz::CompressionMethod::Bzip2
            && e.compressed_size >= 4
        {
            f.seek(SeekFrom::Start(e.data_pos))?;
            let mut magic = [0u8; 3];
            f.read_exact(&mut magic)?;
            if &magic == b"BZh" {
                f.seek(SeekFrom::Start(e.data_pos))?;
                std::io::copy(
                    &mut bzip2::read::BzDecoder::new(f.take(e.compressed_size)),
                    w,
                )?;
                return Ok(());
            }
        }
        self.archive
            .extract_to(i, &mut w, (!pw.is_empty()).then_some(pw))?;
        Ok(())
    }
}
