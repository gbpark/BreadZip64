mod alz;
mod create;
mod extract;
mod format;
mod paths;
pub mod shell;
mod volumes;

use anyhow::{Result, ensure};
pub use create::{PackOptions, ZipEdit, pack};
pub use extract::{Destination, Extracted, SelectionInfo, extract, preview, test};
pub use format::{EXTENSIONS, Encoding, Format, catalog};
pub use paths::{archive_stem, parent_dir};
use std::{
    io,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::SystemTime,
};

pub const PREVIEW_LIMIT: u64 = 8 << 20;
const IO_BUFFER_SIZE: usize = 128 * 1024;

fn reserve_items<T>(items: &mut Vec<T>, additional: usize) -> Result<()> {
    items
        .try_reserve(additional)
        .map_err(|_| anyhow::anyhow!("항목 목록을 저장할 메모리가 부족합니다."))
}

fn add_size(total: u64, bytes: u64) -> Result<u64> {
    total.checked_add(bytes).ok_or_else(|| {
        anyhow::anyhow!("압축 전 크기의 합계가 64비트로 표시할 수 있는 범위를 넘었습니다.")
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub dir: bool,
    pub size: u64,
    pub packed: Option<u64>,
    pub modified: Option<SystemTime>,
    pub locked: bool,
    pub crc: Option<u32>,
}

impl Entry {
    pub(crate) fn new(name: &str, dir: bool, size: u64) -> Result<Self> {
        let name = paths::clean(name)?;
        ensure!(!dir || size == 0, "내용이 있는 폴더 항목입니다. {name}");
        Ok(Self {
            name,
            dir,
            size,
            packed: None,
            modified: None,
            locked: false,
            crc: None,
        })
    }

    pub fn root(&self) -> &str {
        self.name
            .split_once('/')
            .map_or(&self.name, |(root, _)| root)
    }

    pub fn base(&self) -> &str {
        self.name
            .rsplit_once('/')
            .map_or(&self.name, |(_, base)| base)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Catalog {
    pub path: PathBuf,
    pub format: Format,
    pub entries: Vec<Entry>,
    pub total: u64,
    pub packed: u64,
    pub modified: Option<SystemTime>,
    pub encoding: Encoding,
}

impl Catalog {
    pub fn files(&self) -> usize {
        self.entries.iter().filter(|e| !e.dir).count()
    }

    pub fn locked(&self) -> bool {
        self.entries.iter().any(|v| v.locked)
    }

    pub fn single_folder(&self) -> bool {
        self.selection_info(None)
            .is_ok_and(|info| info.single_folder)
    }
}

#[derive(Default)]
struct Status {
    cancel: AtomicBool,
    done: AtomicU64,
    total: AtomicU64,
    current: Mutex<String>,
}

#[derive(Clone, Default)]
pub struct Progress(Arc<Status>);
impl Progress {
    pub fn cancel(&self) {
        self.0.cancel.store(true, Ordering::Relaxed);
    }

    pub fn cancelled(&self) -> bool {
        self.0.cancel.load(Ordering::Relaxed)
    }

    pub fn check(&self) -> io::Result<()> {
        if self.cancelled() {
            Err(io::Error::other("작업을 취소했습니다."))
        } else {
            Ok(())
        }
    }

    pub fn snapshot(&self) -> (u64, u64, String) {
        (
            self.0.done.load(Ordering::Relaxed),
            self.0.total.load(Ordering::Relaxed),
            self.0.current.lock().unwrap().clone(),
        )
    }

    fn reset(&self, total: u64) {
        self.0.total.store(total, Ordering::Relaxed);
        self.0.done.store(0, Ordering::Relaxed);
    }

    fn item(&self, s: &str) -> io::Result<()> {
        self.check()?;
        s.clone_into(&mut self.0.current.lock().unwrap());
        Ok(())
    }

    fn advance(&self, n: u64) {
        self.0.done.fetch_add(n, Ordering::Relaxed);
    }
}

pub fn human(bytes: u64) -> String {
    let mut size = bytes as f64;
    for unit in ["B", "KB", "MB", "GB", "TB", "PB", "EB"] {
        if size < 1024.0 || unit == "EB" {
            return if unit == "B" {
                format!("{bytes} B")
            } else {
                format!("{size:.1} {unit}")
            };
        }
        size /= 1024.0;
    }
    unreachable!()
}

pub fn local_time(st: SystemTime) -> Option<time::OffsetDateTime> {
    let nanos = match st.duration_since(SystemTime::UNIX_EPOCH) {
        Ok(d) => d.as_nanos() as i128,
        Err(e) => -(e.duration().as_nanos() as i128),
    };
    let utc = time::OffsetDateTime::from_unix_timestamp_nanos(nanos).ok()?;
    Some(
        utc.checked_to_offset(
            time::UtcOffset::local_offset_at(utc).unwrap_or(time::UtcOffset::UTC),
        )
        .unwrap_or(utc),
    )
}

pub(crate) fn from_dos(dt: zip::DateTime) -> Option<SystemTime> {
    let dt = time::PrimitiveDateTime::try_from(dt).ok()?;
    let off = time::UtcOffset::local_offset_at(dt.assume_utc()).unwrap_or(time::UtcOffset::UTC);
    Some(dt.assume_offset(off).into())
}
