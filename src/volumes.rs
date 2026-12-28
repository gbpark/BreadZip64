use crate::{Progress, paths};
use anyhow::{Context, Result, bail, ensure};
use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    path::Path,
};

struct Part {
    file: File,
    start: u64,
    prefix: u64,
    end: u64,
}

#[derive(Default)]
pub(crate) struct Volumes {
    parts: Vec<Part>,
    size: u64,
    pos: u64,
    pub(crate) packed: u64,
}

impl Volumes {
    fn add(&mut self, mut file: File, prefix: u64) -> Result<()> {
        ensure!(
            self.parts.len() < 512,
            "분할 파일은 최대 512개까지 지원합니다."
        );
        let bytes = file.metadata()?.len();
        ensure!(bytes > prefix, "비어 있거나 손상된 분할 파일입니다.");
        self.packed = self
            .packed
            .checked_add(bytes)
            .context("분할 압축 파일 크기 오류")?;
        file.seek(SeekFrom::Start(prefix))?;
        self.parts.push(Part {
            file,
            start: self.size,
            prefix,
            end: self.size + (bytes - prefix),
        });
        self.size += bytes - prefix;
        Ok(())
    }

    pub(crate) fn numbered(path: &Path, first: File, p: &Progress) -> Result<Self> {
        let mut result = Self::default();
        result.add(first, 0)?;
        if path.extension().is_some_and(|ext| ext == "001") {
            for i in 2.. {
                p.check()?;
                let next = path.with_extension(format!("{i:03}"));
                if !next.try_exists()? {
                    break;
                }
                paths::ensure_regular(&next)?;
                result.add(File::open(&next)?, 0)?;
            }
        }
        Ok(result)
    }
    // ALZ 조각을 이을 때 16바이트 꼬리와 다음 8바이트 헤더를 건너뛴다.
    pub(crate) fn alz(path: &Path, mut file: File, p: &Progress) -> Result<Self> {
        let mut result = Self::default();
        for index in 0..512 {
            p.check()?;
            let mut header = [0; 8];
            file.rewind()?;
            file.read_exact(&mut header)?;
            ensure!(
                &header[..4] == b"ALZ\x01",
                "ALZ 분할 파일 머리글이 올바르지 않습니다."
            );
            if index != 0 {
                ensure!(
                    u16::from_le_bytes([header[6], header[7]]) == index,
                    "ALZ 분할 파일의 순서가 맞지 않습니다."
                );
            }
            let mut tail = [0; 16];
            file.seek(SeekFrom::End(-16))?;
            file.read_exact(&mut tail)?;
            result.add(file, if index == 0 { 0 } else { 8 })?;
            if &tail[12..] != b"CLZ\x03" {
                return Ok(result);
            }
            let last = result.parts.last_mut().unwrap();
            ensure!(
                last.end - last.start > 16 && &tail[..4] == b"CLZ\x01",
                "ALZ 분할 파일이 손상되었습니다."
            );
            last.end -= 16;
            result.size -= 16;
            let ext = format!("{}{:02}", (b'a' + (index / 100) as u8) as char, index % 100);
            let next = path.with_extension(&ext);
            let next = if next.try_exists()? {
                next
            } else {
                path.with_extension(ext.to_ascii_uppercase())
            };
            paths::ensure_regular(&next)
                .with_context(|| format!("ALZ 분할 파일을 찾을 수 없습니다. {}", next.display()))?;
            file = File::open(next)?;
        }
        bail!("ALZ 분할 파일이 512개를 넘습니다.")
    }

    pub(crate) fn egg(path: &Path, mut first: File, p: &Progress) -> Result<Self> {
        let mut result = Self::default();
        let mut head = egg_header(&mut first)?;
        ensure!(
            head.previous == 0,
            "분할 EGG 파일은 첫 번째 파일(.vol1.egg)을 여세요."
        );
        result.add(first, 0)?;
        if head.next != 0 {
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .context("분할 EGG 파일 이름 오류")?;
            ensure!(
                name.to_ascii_lowercase().ends_with(".vol1.egg"),
                "첫 번째 분할 파일 이름은 .vol1.egg로 끝나야 합니다."
            );
            let prefix = &name[..name.len() - 5];
            let suffix = &name[name.len() - 4..];
            for i in 2.. {
                p.check()?;
                let next = path.with_file_name(format!("{prefix}{i}{suffix}"));
                paths::ensure_regular(&next)
                    .with_context(|| format!("분할 파일을 찾을 수 없습니다. {}", next.display()))?;
                let mut file = File::open(&next)?;
                let next_head = egg_header(&mut file)?;
                ensure!(
                    head.next == next_head.id && head.id == next_head.previous,
                    "분할 EGG 파일 순서가 맞지 않습니다. {}",
                    next.display()
                );
                result.add(file, next_head.skip)?;
                head = next_head;
                if head.next == 0 {
                    break;
                }
            }
        }
        Ok(result)
    }
}

impl Read for Volumes {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() || self.pos >= self.size {
            return Ok(0);
        }
        let i = self.parts.partition_point(|part| part.end <= self.pos);
        let part = &mut self.parts[i];
        let n = (part.end - self.pos).min(buf.len() as u64) as usize;
        // 목록 조회로 바뀐 조각의 읽기 위치를 재설정한다.
        if self.pos == part.start {
            part.file.seek(SeekFrom::Start(part.prefix))?;
        }
        let n = part.file.read(&mut buf[..n])?;
        if n == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "분할 파일이 잘렸습니다.",
            ));
        }
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for Volumes {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        let next = match from {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::Current(0) => return Ok(self.pos),
            SeekFrom::Current(delta) => self.pos.checked_add_signed(delta),
            SeekFrom::End(delta) => self.size.checked_add_signed(delta),
        }
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "잘못된 압축 데이터 위치입니다.",
            )
        })?;
        if next < self.size {
            let i = self.parts.partition_point(|part| part.end <= next);
            let part = &mut self.parts[i];
            part.file
                .seek(SeekFrom::Start(part.prefix + (next - part.start)))?;
        }
        self.pos = next;
        Ok(next)
    }
}

struct EggHeader {
    id: u32,
    previous: u32,
    next: u32,
    skip: u64,
}

fn egg_header(f: &mut File) -> Result<EggHeader> {
    fn bytes<const N: usize>(f: &mut File) -> io::Result<[u8; N]> {
        let mut buffer = [0; N];
        f.read_exact(&mut buffer)?;
        Ok(buffer)
    }
    f.rewind()?;
    ensure!(bytes::<4>(f)? == *b"EGGA", "EGG 파일이 아닙니다.");
    f.seek(SeekFrom::Start(6))?;
    let id = u32::from_le_bytes(bytes(f)?);
    f.seek(SeekFrom::Start(14))?;
    let (mut previous, mut next) = (0, 0);
    for _ in 0..1024 {
        let tag = u32::from_le_bytes(bytes(f)?);
        if tag == 0x08e28222 {
            return Ok(EggHeader {
                id,
                previous,
                next,
                skip: f.stream_position()?,
            });
        }
        let flags = bytes::<1>(f)?[0];
        let mut size = if flags & 1 == 1 {
            u32::from_le_bytes(bytes(f)?)
        } else {
            u16::from_le_bytes(bytes(f)?) as u32
        };
        if tag == 0x24f5a262 {
            ensure!(size >= 8, "분할 EGG 헤더 길이 오류");
            previous = u32::from_le_bytes(bytes(f)?);
            next = u32::from_le_bytes(bytes(f)?);
            size -= 8;
        }
        f.seek(SeekFrom::Current(i64::from(size)))?;
    }
    bail!("EGG 헤더가 너무 깁니다.")
}
