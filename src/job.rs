use crate::{
    forms::{ExtractPlan, PackForm},
    preview::{PreviewData, render_preview},
};
use anyhow::{Context as _, Result};
use breadzip64::{self as bz, Catalog, Destination, Encoding, Progress};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    thread::{self, JoinHandle},
};

pub enum Task {
    Open(PathBuf, Option<Destination>),
    Pack(PackForm),
    Extract(ExtractPlan),
    Test,
    Preview(usize),
}

impl Task {
    fn title(&self) -> &'static str {
        match self {
            Self::Open(..) => "목록 읽는 중",
            Self::Pack(_) => "압축하는 중",
            Self::Extract(_) => "압축 푸는 중",
            Self::Test => "압축 파일 검사 중",
            Self::Preview(_) => "미리보기 준비 중",
        }
    }
}

pub enum Outcome {
    Opened(Catalog),
    Extracted(bz::Extracted),
    Checked(usize),
    Preview(String, PreviewData),
}

pub struct Job {
    pub title: &'static str,
    pub progress: Progress,
    handle: JoinHandle<Completion>,
}

pub struct Completion {
    pub task: Task,
    pub password: String,
    pub result: Result<Outcome>,
}

impl Job {
    pub fn spawn(
        ctx: &egui::Context,
        task: Task,
        catalog: Option<Arc<Catalog>>,
        encoding: Encoding,
        password: String,
    ) -> Self {
        let title = task.title();
        let progress = Progress::default();
        let tracker = progress.clone();
        let wake = ctx.clone();
        let handle = thread::spawn(move || {
            let result = perform(&task, catalog.as_deref(), encoding, &password, &tracker);
            wake.request_repaint();
            Completion {
                task,
                password,
                result,
            }
        });
        Self {
            title,
            progress,
            handle,
        }
    }

    pub fn is_finished(&self) -> bool {
        self.handle.is_finished()
    }

    pub fn join(self) -> Result<Completion> {
        self.handle
            .join()
            .map_err(|_| anyhow::anyhow!("압축 처리 중 오류가 발생했습니다."))
    }
}

fn perform(
    task: &Task,
    doc: Option<&Catalog>,
    encoding: Encoding,
    password: &str,
    progress: &Progress,
) -> Result<Outcome> {
    let current = || doc.context("압축 파일을 먼저 열어 주세요.");
    match task {
        Task::Open(path, _) => Ok(Outcome::Opened(bz::catalog(
            path, encoding, password, progress,
        )?)),
        Task::Pack(form) => {
            let dest = Path::new(&form.dest);
            let edit = match &form.excluded {
                Some(indices) => Some(bz::ZipEdit {
                    base: current()?,
                    remove: indices,
                }),
                None => None,
            };
            bz::pack(dest, &form.inputs, &form.options, edit, progress)?;
            Ok(Outcome::Opened(
                bz::catalog(dest, Encoding::Auto, &form.options.password, progress)
                    .context("압축은 완료했지만 새 파일을 다시 열 수 없습니다.")?,
            ))
        }
        Task::Extract(form) => Ok(Outcome::Extracted(bz::extract(
            current()?,
            Path::new(&form.path),
            form.mode,
            form.selected.as_deref(),
            password,
            progress,
        )?)),
        Task::Test => {
            let catalog = current()?;
            bz::test(catalog, password, progress)?;
            Ok(Outcome::Checked(catalog.files()))
        }
        Task::Preview(i) => {
            let catalog = current()?;
            let name = catalog
                .entries
                .get(*i)
                .context("항목을 찾을 수 없습니다.")?
                .base()
                .to_owned();
            let data = bz::preview(catalog, *i, password, progress)?;
            let preview = render_preview(&name, data)?;
            Ok(Outcome::Preview(name, preview))
        }
    }
}
