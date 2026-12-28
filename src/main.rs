#![cfg_attr(windows, windows_subsystem = "windows")]

mod art;
mod browser;
mod dialogs;
mod forms;
#[cfg(test)]
mod gui_tests;
mod job;
mod paint;
mod preview;
mod surface;

use anyhow::Result;
use art::Art;
use breadzip64::{self as bz, Catalog, Destination, Encoding, Format};
use browser::Browser;
use dialogs::Dialog;
use egui::{Context, Ui, vec2};
use egui_software_backend::{SoftwareBackend, SoftwareBackendAppConfiguration};
use forms::{ExtractPlan, PackForm};
use job::{Completion, Job, Outcome, Task};
use preview::PreviewData;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    if args.len() == 2 && args[0] == Path::new("--bread") {
        if let Err(e) = bz::shell::bread_folder(&args[1]) {
            rfd::MessageDialog::new()
                .set_title("빵 폴더 만들기")
                .set_description(format!("{e:#}"))
                .set_level(rfd::MessageLevel::Error)
                .show();
        }
        return;
    }
    let settings = SoftwareBackendAppConfiguration::new()
        .inner_size(Some(vec2(1010., 657.)))
        .min_inner_size(Some(vec2(790., 508.)))
        .icon(Some(Arc::new(paint::icon())))
        .title(Some("빵집 64".into()));
    if let Err(error) = egui_software_backend::run_app_with_software_backend(settings, |ctx| {
        let mut app = App::new(&ctx);
        app.launch(&ctx, &args);
        app
    }) {
        rfd::MessageDialog::new()
            .set_title("빵집 64")
            .set_description(error.to_string())
            .set_level(rfd::MessageLevel::Error)
            .show();
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

fn show_folder(path: &Path) -> Result<()> {
    let path = std::path::absolute(path)?;
    #[cfg(windows)]
    let command = "explorer.exe";
    #[cfg(target_os = "macos")]
    let command = "open";
    #[cfg(not(any(windows, target_os = "macos")))]
    let command = "xdg-open";
    std::process::Command::new(command).arg(path).spawn()?;
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    New,
    Open,
    Close,
    Extract,
    Smart,
    Add,
    Remove,
    Test,
    Show(usize),
    Settings,
    About,
    Exit,
    Bread,
    Folder,
}

struct App {
    art: Art,
    doc: Option<Arc<Catalog>>,
    browser: Browser,
    dialog: Option<Dialog>,
    job: Option<Job>,
    secret: String,
    encoding: Encoding,
    message: String,
    last_dir: Option<PathBuf>,
    recent: Vec<PathBuf>,
}

impl App {
    fn new(ctx: &Context) -> Self {
        paint::style(ctx);
        Self {
            art: Art::new(ctx),
            doc: None,
            browser: Browser::default(),
            dialog: None,
            job: None,
            secret: String::new(),
            encoding: Encoding::Auto,
            message: String::new(),
            last_dir: None,
            recent: vec![],
        }
    }

    fn launch(&mut self, ctx: &Context, args: &[PathBuf]) {
        let Some(first) = args.first() else {
            return;
        };
        let opt = first.to_str().unwrap_or_default();
        if let Some(path) = args.get(1) {
            match opt {
                "--pack" => {
                    self.compose(args[1..].to_vec());
                    return;
                }
                "--here" | "--smart" | "--open" => {
                    let mode = match opt {
                        "--here" => Some(Destination::Here),
                        "--smart" => Some(Destination::Smart),
                        _ => None,
                    };
                    self.start(ctx, Task::Open(path.clone(), mode), String::new());
                    return;
                }
                _ => (),
            }
        }
        self.accept(ctx, args.to_vec(), true)
    }

    fn accept(&mut self, ctx: &Context, paths: Vec<PathBuf>, force: bool) {
        if paths.is_empty() {
            return;
        }
        if let Some(Dialog::Compose(c)) = self.dialog.as_mut() {
            c.add(paths);
            return;
        }
        if self.job.is_some() || self.dialog.is_some() {
            return;
        }
        let first = &paths[0];
        let ext = first
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase();
        if paths.len() == 1 && first.is_file() && (force || bz::EXTENSIONS.contains(&ext.as_str()))
        {
            self.start(ctx, Task::Open(first.clone(), None), String::new())
        } else {
            self.compose(paths)
        }
    }

    fn error(&mut self, e: anyhow::Error) {
        self.dialog = Some(Dialog::Error(format!("{e:#}"), None));
    }

    fn compose(&mut self, inputs: Vec<PathBuf>) {
        self.dialog = Some(Dialog::Compose(PackForm::new(inputs)));
    }

    fn action(&mut self, ctx: &Context, action: Action) {
        if self.job.is_some() || self.dialog.is_some() {
            return;
        }
        match action {
            Action::New => self.compose(vec![]),
            Action::Open => {
                let mut dlg = rfd::FileDialog::new()
                    .set_title("압축 파일 열기")
                    .add_filter("압축 파일", bz::EXTENSIONS)
                    .add_filter("모든 파일", &["*"]);
                if let Some(ref c) = self.doc {
                    dlg = dlg.set_directory(bz::parent_dir(&c.path));
                }
                if let Some(path) = dlg.pick_file() {
                    self.start(ctx, Task::Open(path, None), String::new());
                }
            }
            Action::Close => {
                self.doc = None;
                self.secret.clear();
                self.browser = Browser::default();
                self.message.clear();
                self.last_dir = None;
                ctx.send_viewport_cmd(egui::ViewportCommand::Title("빵집 64".into()));
            }
            Action::Settings => self.dialog = Some(Dialog::Settings(self.encoding)),
            Action::About => self.dialog = Some(Dialog::About),
            Action::Exit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Action::Bread => {
                self.dialog = Some(Dialog::Bread(0));
            }
            Action::Folder => {
                if let Some(path) = self
                    .last_dir
                    .as_deref()
                    .or_else(|| self.doc.as_ref().map(|c| bz::parent_dir(&c.path)))
                    && let Err(e) = show_folder(path)
                {
                    self.error(e);
                }
            }
            Action::Extract | Action::Smart => {
                let Some(catalog) = self.doc.as_deref() else {
                    return;
                };
                let selected = self.browser.selection();
                match ExtractPlan::new(catalog, Destination::Smart, selected) {
                    Ok(plan) if action == Action::Smart => self.begin(ctx, Task::Extract(plan)),
                    Ok(plan) => self.dialog = Some(Dialog::Extract(plan)),
                    Err(error) => self.error(error),
                }
            }
            Action::Add | Action::Remove => {
                let Some(catalog) = self.doc.as_deref() else {
                    return;
                };
                if catalog.format != Format::Zip || self.browser.locked {
                    return;
                }
                let excluded = if action == Action::Remove {
                    let Some(selected) = self.browser.selection() else {
                        return;
                    };
                    selected
                } else {
                    Default::default()
                };
                self.dialog = Some(Dialog::Compose(PackForm::edit(catalog, excluded)));
            }
            Action::Test if self.doc.is_some() => self.begin(ctx, Task::Test),
            Action::Show(index) if self.doc.is_some() => self.begin(ctx, Task::Preview(index)),
            Action::Test | Action::Show(_) => {}
        }
    }

    fn begin(&mut self, ctx: &Context, task: Task) {
        let locked = match &task {
            Task::Preview(index) => self
                .doc
                .as_ref()
                .and_then(|c| c.entries.get(*index))
                .is_some_and(|e| e.locked),
            Task::Test => self.browser.locked,
            Task::Extract(plan) => plan.info.locked,
            _ => false,
        };
        if locked && self.secret.is_empty() {
            self.dialog = Some(Dialog::Password(task, String::new(), false));
        } else if matches!(task, Task::Pack(_)) {
            self.start(ctx, task, String::new());
        } else {
            self.start(ctx, task, self.secret.clone());
        }
    }

    fn start(&mut self, ctx: &Context, task: Task, password: String) {
        if self.job.is_some() {
            return;
        }
        self.dialog = None;
        self.job = Some(Job::spawn(
            ctx,
            task,
            self.doc.clone(),
            self.encoding,
            password,
        ));
        ctx.request_repaint();
    }

    fn poll(&mut self, ctx: &Context) {
        let Some(job) = self.job.take_if(|job| job.is_finished()) else {
            return;
        };
        let cancelled = job.progress.cancelled();
        match job.join() {
            Ok(done) => self.complete(ctx, done, cancelled),
            Err(error) => self.error(error),
        }
        ctx.request_repaint();
    }

    fn complete(&mut self, ctx: &Context, done: Completion, cancelled: bool) {
        let Completion {
            task,
            result,
            password,
        } = done;
        let outcome = match result {
            Ok(outcome) => outcome,
            Err(_) if cancelled => {
                self.message = "작업을 취소했습니다.".into();
                return;
            }
            Err(error) => {
                self.dialog = Some(Dialog::failure(task, error, !password.is_empty()));
                return;
            }
        };
        self.secret = password;
        match outcome {
            Outcome::Opened(catalog) => self.opened(ctx, catalog, task),
            Outcome::Checked(files) => {
                self.message = format!("검사 완료 · 파일 {files}개 정상");
                self.dialog = Some(Dialog::Info(
                    "검사를 마쳤습니다".into(),
                    format!(
                        "{files}개 파일을 모두 읽었습니다. 데이터 길이와 압축 형식이 제공하는 무결성 검사에서 오류가 없었습니다."
                    ),
                ));
            }
            Outcome::Extracted(done) => {
                self.message = format!("압축 풀기 완료 · 파일 {}개", done.files);
                self.last_dir = Some(done.folder.clone());
                self.dialog = Some(Dialog::Complete(done));
            }
            Outcome::Preview(name, data) => {
                self.dialog = Some(match data {
                    PreviewData::Text(text) => Dialog::Text(name, text),
                    PreviewData::Image(img) => Dialog::Image(
                        name,
                        ctx.load_texture("preview", img, egui::TextureOptions::LINEAR),
                    ),
                });
            }
        }
    }

    fn opened(&mut self, ctx: &Context, catalog: Catalog, task: Task) {
        let name = file_name(&catalog.path);
        self.last_dir = None;
        self.message.clear();
        let extract = match task {
            Task::Pack(form) => {
                self.message = format!("압축 완료 · {}", bz::human(catalog.packed));
                self.last_dir = Some(bz::parent_dir(&catalog.path).into());
                self.secret = form.options.password;
                None
            }
            Task::Open(_, Some(mode)) => Some(ExtractPlan::new(&catalog, mode, None)),
            _ => None,
        };
        self.recent.retain(|p| p != &catalog.path);
        self.recent.insert(0, catalog.path.clone());
        self.recent.truncate(5);
        self.browser = Browser::new(&catalog);
        self.doc = Some(Arc::new(catalog));
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(format!(
            "{name}   —   빵집 64"
        )));
        if let Some(plan) = extract {
            match plan {
                Ok(plan) => self.begin(ctx, Task::Extract(plan)),
                Err(error) => self.error(error),
            }
        }
    }

    fn frame(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        self.poll(&ctx);
        let dropped: Vec<_> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|v| v.path.clone())
                .collect()
        });
        if !dropped.is_empty() {
            self.accept(&ctx, dropped, false);
        }
        if self.job.is_none() && self.dialog.is_none() {
            self.keys(&ctx);
        }
        let mut action = None;
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(paint::WHITE))
            .show_inside(ui, |ui| {
                action = self.surface(ui);
            });
        if let Some(a) = action {
            self.action(&ctx, a);
        }
        if let Some(job) = self.job.as_ref() {
            dialogs::busy(&ctx, job);
            ctx.request_repaint_after(Duration::from_millis(55));
        } else if let Some(dialog) = self.dialog.take() {
            self.popover(&ctx, dialog);
        }
    }
}

impl egui_software_backend::App for App {
    fn ui(&mut self, ui: &mut Ui, _: &mut SoftwareBackend) {
        self.frame(ui)
    }

    fn on_exit(&mut self, _: &Context) {
        if let Some(j) = self.job.take() {
            j.progress.cancel();
            let _ = j.join();
        }
    }
}
