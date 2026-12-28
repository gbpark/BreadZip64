use crate::{
    App, Job, Task, file_name,
    forms::{ExtractPlan, PackForm},
    paint::*,
    show_folder,
};
use breadzip64::{self as bz, Destination, Encoding, Format, human};
use egui::*;
use std::path::Path;

pub enum Dialog {
    Compose(PackForm),
    Extract(ExtractPlan),
    Password(Task, String, bool),
    Settings(Encoding),
    Text(String, String),
    Image(String, TextureHandle),
    Complete(bz::Extracted),
    Error(String, Option<Task>),
    Info(String, String),
    About,
    Bread(usize),
}

impl Dialog {
    pub fn failure(task: Task, error: anyhow::Error, tried_password: bool) -> Self {
        let message = format!("{error:#}");
        let lower = message.to_ascii_lowercase();
        let password_error = ["password", "encrypted", "암호를 확인", "암호가 필요"]
            .iter()
            .any(|phrase| lower.contains(phrase));
        if password_error && !matches!(task, Task::Pack(_)) {
            Self::Password(task, String::new(), tried_password)
        } else {
            Self::Error(message, Some(task))
        }
    }
}

fn popup(id: &str) -> Modal {
    Modal::new(Id::new(id))
        .backdrop_color(Color32::from_black_alpha(78))
        .frame(
            Frame::NONE
                .fill(WHITE)
                .inner_margin(23)
                .corner_radius(14)
                .stroke(Stroke::new(1.0f32, RULE)),
        )
}

fn edit_path(ui: &mut Ui, path: &mut String, save: Option<Format>) {
    ui.horizontal(|ui| {
        let w = ui.available_width() - 92.;
        ui.add_sized(
            [w, 34.],
            TextEdit::singleline(path)
                .margin(Margin::symmetric(8, 8))
                .font(font(14., false))
                .hint_text(if save.is_some() {
                    "새 압축 파일 경로"
                } else {
                    "대상 폴더"
                }),
        );
        if button(ui, "찾아보기", false).clicked() {
            let mut dialog = rfd::FileDialog::new();
            let current = Path::new(path);
            let picked = if let Some(format) = save {
                let ext = format.label().to_ascii_lowercase();
                if !path.is_empty() {
                    dialog = dialog
                        .set_directory(bz::parent_dir(current))
                        .set_file_name(file_name(current));
                }
                dialog
                    .set_title("새 파일로 저장")
                    .add_filter(format.label(), &[ext.as_str()])
                    .save_file()
            } else {
                dialog
                    .set_directory(current)
                    .set_title("압축을 풀 폴더")
                    .pick_folder()
            };
            if let Some(selected) = picked {
                *path = selected.display().to_string();
            }
        }
    });
}

fn secret(ui: &mut Ui, pw: &mut String, placeholder: &str) -> Response {
    ui.add_sized(
        [ui.available_width(), 34.],
        TextEdit::singleline(pw)
            .margin(Margin::symmetric(8, 8))
            .password(true)
            .hint_text(placeholder),
    )
}

fn finish(ui: &mut Ui, label: &str, enabled: bool, reply: &mut DialogReply) -> bool {
    ui.add_space(3.);
    ui.separator();
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let ok = ui
                .add_enabled_ui(enabled, |ui| button(ui, label, true))
                .inner
                .clicked();
            if button(ui, "취소", false).clicked() {
                *reply = DialogReply::Close;
            }
            ok
        })
        .inner
    })
    .inner
}

pub fn busy(ctx: &Context, job: &Job) {
    let (done, total, name) = job.progress.snapshot();
    popup("busy").show(ctx, |ui| {
        ui.set_width(426.);
        heading(ui, job.title);
        ui.add(Label::new(RichText::new(&name).size(14.).color(MID)).truncate())
            .on_hover_text(&name);
        if total == 0 {
            ui.spinner();
        } else {
            ui.add(
                ProgressBar::new(done as f32 / total as f32)
                    .desired_height(9.)
                    .fill(TEAL),
            );
            note(
                ui,
                &format!(
                    "{}  /  {}     {:.0}%",
                    human(done),
                    human(total),
                    (done as f64 / total as f64) * 100.
                ),
            );
        }
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if job.progress.cancelled() {
                    note(ui, "작업을 정리하고 있습니다…");
                } else if button(ui, "취소", false).clicked() {
                    job.progress.cancel();
                }
            })
        });
    });
}

impl App {
    pub(super) fn popover(&mut self, ctx: &Context, mut dialog: Dialog) {
        let mut reply = DialogReply::default();
        let is_viewer = matches!(dialog, Dialog::Image(..) | Dialog::Text(..));
        let w = if is_viewer {
            (ctx.content_rect().width() - 106.).min(790.)
        } else if matches!(dialog, Dialog::Bread(_)) {
            630.
        } else {
            498.
        };
        let max_h = ctx.content_rect().height() - 66.;
        let info = popup("dialog").show(ctx, |ui| {
            ui.set_width(w);
            ui.set_max_height(max_h);
            if max_h < 508. {
                ui.spacing_mut().item_spacing.y = 5.;
                ui.spacing_mut().interact_size.y = 27.;
            }

            ScrollArea::vertical()
                .max_height(max_h)
                .min_scrolled_height(max_h)
                .auto_shrink([false, true])
                .id_salt(std::mem::discriminant(&dialog))
                .show(ui, |ui| {
                    self.dialog_contents(ui, &mut dialog, w, max_h, &mut reply);
                });
        });
        match (reply, dialog) {
            (DialogReply::Keep, dialog) if !info.should_close() => self.dialog = Some(dialog),
            (DialogReply::Next(next), _) => self.dialog = Some(next),
            (DialogReply::Submit, Dialog::Compose(form)) => self.begin(ctx, Task::Pack(form)),
            (DialogReply::Submit, Dialog::Extract(plan)) => self.begin(ctx, Task::Extract(plan)),
            (DialogReply::Submit, Dialog::Password(task, password, _)) => {
                self.start(ctx, task, password)
            }
            (DialogReply::Submit, Dialog::Settings(encoding)) if encoding != self.encoding => {
                self.encoding = encoding;
                if let Some(catalog) = &self.doc {
                    self.start(
                        ctx,
                        Task::Open(catalog.path.clone(), None),
                        self.secret.clone(),
                    );
                }
            }
            (DialogReply::Retry, Dialog::Error(_, Some(Task::Pack(form)))) => {
                self.dialog = Some(Dialog::Compose(form));
            }
            (DialogReply::Retry, Dialog::Error(_, Some(Task::Extract(plan)))) => {
                self.dialog = Some(Dialog::Extract(plan));
            }
            (DialogReply::AskPassword, Dialog::Error(_, Some(task))) => {
                self.dialog = Some(Dialog::Password(task, String::new(), false));
            }
            _ => {}
        }
    }

    fn folder_picker(&self, ui: &mut Ui, choice: &mut usize, w: f32, max_h: f32) {
        ui.spacing_mut().scroll = egui::style::ScrollStyle::solid();
        ScrollArea::vertical()
            .max_height(if max_h < 508. { 245. } else { 328. })
            .id_salt("bread_icons")
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                const COLS: usize = 6;
                let cell = vec2((w - 18.) / COLS as f32, 79.);
                ui.spacing_mut().item_spacing = vec2(0., 4.);
                for (row, chunk) in bz::shell::FOLDERS.chunks(COLS).enumerate() {
                    ui.horizontal(|ui| {
                        for (col, name) in chunk.iter().enumerate() {
                            let i = row * COLS + col;
                            let (rect, res) = ui.allocate_exact_size(cell, Sense::click());
                            let res = res.on_hover_cursor(CursorIcon::PointingHand);
                            if res.clicked() {
                                *choice = i;
                            }
                            let p = ui.painter();
                            let selected = i == *choice;
                            if selected || res.hovered() {
                                p.rect_filled(
                                    rect.shrink(2.),
                                    8,
                                    if selected { MINT } else { CLOUD },
                                );
                            }
                            if selected {
                                p.rect_stroke(
                                    rect.shrink(2.),
                                    8,
                                    Stroke::new(1.0f32, TEAL),
                                    StrokeKind::Inside,
                                );
                            }
                            let center = rect.center() - vec2(0., 10.);
                            logo_at(p, self.art.folder_at(i), center, 48.);
                            text(
                                p,
                                rect.center() + vec2(0., 24.),
                                Align2::CENTER_CENTER,
                                *name,
                                13.5,
                                selected,
                                if selected { TEAL } else { INK },
                            );
                        }
                    });
                }
            });
    }
}

#[derive(Default)]
enum DialogReply {
    #[default]
    Keep,
    Close,
    Submit,
    Retry,
    AskPassword,
    Next(Dialog),
}

impl App {
    fn dialog_contents(
        &mut self,
        ui: &mut Ui,
        dialog: &mut Dialog,
        w: f32,
        max_h: f32,
        reply: &mut DialogReply,
    ) {
        match dialog {
            Dialog::Compose(f) => self.compose_form(ui, f, w, max_h, reply),
            Dialog::Extract(f) => self.extract_form(ui, f, reply),
            Dialog::Password(_, pw, retry) => {
                heading(ui, "압축 파일 암호");
                if *retry {
                    ui.colored_label(RED, "암호가 맞지 않거나 파일이 손상되었습니다.");
                }
                note(ui, "입력한 암호는 이 파일을 열어 두는 동안에만 기억합니다.");
                let field = secret(ui, pw, "암호 입력");
                field.request_focus();
                if finish(ui, "확인", !pw.is_empty(), reply)
                    || (!pw.is_empty() && ui.ctx().input(|i| i.key_pressed(Key::Enter)))
                {
                    *reply = DialogReply::Submit;
                }
            }
            Dialog::Settings(enc) => self.settings_form(ui, enc, reply),
            Dialog::Complete(done) => {
                heading(ui, "압축을 풀었습니다");
                note(ui, &format!("파일 {}개를 저장했습니다.", done.files));
                ui.label(done.folder.display().to_string());
                if done.renamed {
                    note(ui, "기존 파일을 보존하기 위해 새 항목에 번호를 붙였습니다.");
                }
                ui.horizontal(|ui| {
                    if button(ui, "폴더 열기", true).clicked() {
                        *reply = match show_folder(&done.folder) {
                            Ok(()) => DialogReply::Close,
                            Err(e) => DialogReply::Next(Dialog::Error(e.to_string(), None)),
                        };
                    }
                    if button(ui, "닫기", false).clicked() {
                        *reply = DialogReply::Close;
                    }
                });
            }
            Dialog::Error(msg, attempt) => Self::error_dialog(ui, msg, attempt.as_ref(), reply),
            Dialog::Info(title, msg) => {
                heading(ui, title);
                ui.label(msg.as_str());
                if button(ui, "확인", true).clicked() {
                    *reply = DialogReply::Close;
                }
            }
            Dialog::Text(name, s) => {
                heading(ui, name);
                ScrollArea::both()
                    .id_salt("text")
                    .max_height(max_h - 120.)
                    .show(ui, |ui| {
                        ui.add(
                            Label::new(RichText::new(s.as_str()).font(font(15., false)))
                                .selectable(true),
                        );
                    });
                ui.horizontal(|ui| {
                    if button(ui, "닫기", true).clicked() {
                        *reply = DialogReply::Close;
                    }
                    if button(ui, "내용 복사", false).clicked() {
                        ui.ctx().copy_text(s.clone());
                    }
                });
            }
            Dialog::Image(name, texture) => {
                heading(ui, name);
                ui.vertical_centered(|ui| {
                    ui.add(
                        Image::new(&*texture)
                            .max_size(vec2(w - 15., max_h - 120.))
                            .shrink_to_fit(),
                    );
                });
                if button(ui, "닫기", true).clicked() {
                    *reply = DialogReply::Close;
                }
            }
            Dialog::Bread(choice) => self.bread_dialog(ui, choice, w, max_h, reply),
            Dialog::About => self.about_dialog(ui, reply),
        }
    }

    fn error_dialog(ui: &mut Ui, msg: &str, attempt: Option<&Task>, reply: &mut DialogReply) {
        heading(ui, "작업을 마치지 못했습니다");
        ui.colored_label(RED, msg);
        ui.horizontal(|ui| {
            if button(ui, "닫기", true).clicked() {
                *reply = DialogReply::Close;
            }
            if let Some(op) = attempt {
                let retry = match op {
                    Task::Pack(_) => Some("압축 설정으로"),
                    Task::Extract(_) => Some("풀기 설정으로"),
                    _ => None,
                };
                if let Some(label) = retry
                    && button(ui, label, false).clicked()
                {
                    *reply = DialogReply::Retry;
                }
                if !matches!(op, Task::Pack(_)) && button(ui, "암호 입력", false).clicked() {
                    *reply = DialogReply::AskPassword;
                }
            }
        });
    }

    fn bread_dialog(
        &mut self,
        ui: &mut Ui,
        choice: &mut usize,
        w: f32,
        max_h: f32,
        reply: &mut DialogReply,
    ) {
        heading(ui, "빵 폴더 만들기");
        note(
            ui,
            &format!(
                "{}가지 중 하나를 고르세요. 같은 이름이 있으면 번호를 붙입니다.",
                bz::shell::FOLDERS.len()
            ),
        );
        ui.add_space(3.);
        self.folder_picker(ui, choice, w, max_h);
        ui.add_space(2.);
        let name = bz::shell::FOLDERS[*choice];
        if cfg!(windows) {
            note(
                ui,
                "폴더 아이콘은 실행 파일에 들어 있습니다. 프로그램을 옮기면 기본 그림으로 보일 수 있습니다.",
            );
        }
        if finish(ui, &format!("‘{name}’ 만들 위치 선택"), true, reply)
            && let Some(dir) = rfd::FileDialog::new()
                .set_title("빵 폴더를 만들 위치")
                .pick_folder()
        {
            match bz::shell::bread_folder_with(&dir, Some(*choice)) {
                Ok(path) => {
                    self.message = format!("{} 폴더를 만들었습니다.", file_name(&path));
                    self.last_dir = Some(dir);
                    *reply = DialogReply::Next(Dialog::Info(
                        "빵 폴더를 만들었습니다".into(),
                        path.display().to_string(),
                    ));
                }
                Err(e) => *reply = DialogReply::Next(Dialog::Error(format!("{e:#}"), None)),
            }
        }
    }

    fn about_dialog(&self, ui: &mut Ui, reply: &mut DialogReply) {
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(52., 54.), Sense::hover());
            logo_at(ui.painter(), self.art.main(), r.center(), 48.);
            ui.vertical(|ui| {
                heading(ui, "빵집 64");
                ui.label(
                    RichText::new("Shout out to 양병규")
                        .font(font(15., true))
                        .color(TEAL),
                );
            });
        });
        ui.separator();
        ui.columns(2, |columns| {
            for (column, items) in columns.iter_mut().zip([
                [
                    ("Ctrl+N", "새 압축"),
                    ("Ctrl+O", "열기"),
                    ("F4", "압축 풀기"),
                    ("Ctrl+T", "검사"),
                ],
                [
                    ("Ctrl+F", "검색"),
                    ("Ctrl+A", "모두 선택"),
                    ("Enter", "폴더 열기 또는 미리보기"),
                    ("Backspace", "상위 폴더"),
                ],
            ]) {
                column.spacing_mut().interact_size.y = 24.;
                column.spacing_mut().item_spacing.y = 6.;
                for (key, action) in items {
                    column.horizontal(|ui| {
                        ui.add_sized(
                            [78., 24.],
                            Label::new(RichText::new(key).font(font(14., true)).color(INK))
                                .halign(Align::Min),
                        );
                        note(ui, action);
                    });
                }
            }
        });
        ui.separator();
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if button(ui, "확인", true).clicked() {
                    *reply = DialogReply::Close;
                }
            });
        });
    }

    fn compose_form(
        &mut self,
        ui: &mut Ui,
        f: &mut PackForm,
        w: f32,
        max_h: f32,
        reply: &mut DialogReply,
    ) {
        let editing = f.excluded.is_some();
        heading(
            ui,
            if editing {
                "ZIP 사본 만들기"
            } else {
                "새 압축 만들기"
            },
        );
        if let Some(excluded) = &f.excluded {
            note(
                ui,
                &format!(
                    "원본은 그대로 두고 {}개 항목을 제외한 사본을 만듭니다.",
                    excluded.len()
                ),
            );
        }
        ui.horizontal(|ui| {
            if button(ui, "파일 추가", false).clicked()
                && let Some(files) = rfd::FileDialog::new().pick_files()
            {
                f.add(files);
            }
            if button(ui, "폴더 추가", false).clicked()
                && let Some(path) = rfd::FileDialog::new().pick_folder()
            {
                f.add(vec![path]);
            }
            note(ui, &format!("추가할 항목 {}개", f.inputs.len()));
        });
        Frame::NONE
            .fill(CLOUD)
            .stroke(Stroke::new(1.0f32, RULE))
            .corner_radius(7)
            .inner_margin(7)
            .show(ui, |ui| {
                ui.set_min_width(w - 17.);
                if f.inputs.is_empty() {
                    ui.set_min_height(if max_h < 508. { 37. } else { 58. });
                    ui.vertical_centered(|ui| {
                        ui.add_space(if max_h < 508. { 8. } else { 16. });
                        note(ui, "파일이나 폴더를 여기에 놓으세요.");
                    });
                } else {
                    let mut remove = None;
                    let row_height = ui.spacing().interact_size.y.max(22.);
                    ScrollArea::vertical()
                        .id_salt("inputs")
                        .max_height(if max_h < 508. { 66. } else { 104. })
                        .show_rows(ui, row_height, f.inputs.len(), |ui, visible| {
                            for i in visible {
                                let path = &f.inputs[i];
                                ui.horizontal(|ui| {
                                    ui.add_sized(
                                        [w - 64., 22.],
                                        Label::new(RichText::new(file_name(path)).size(14.))
                                            .truncate()
                                            .halign(Align::Min),
                                    )
                                    .on_hover_text(path.display().to_string());
                                    if ui
                                        .small_button("×")
                                        .on_hover_text("목록에서 빼기")
                                        .clicked()
                                    {
                                        remove = Some(i);
                                    }
                                });
                            }
                        });
                    if let Some(i) = remove {
                        f.inputs.remove(i);
                    }
                }
            });
        if !editing {
            ui.horizontal(|ui| {
                ui.label("형식");
                for format in Format::WRITABLE {
                    if ui
                        .selectable_label(f.options.format == format, format.label())
                        .clicked()
                        && format != f.options.format
                    {
                        f.change_format(format);
                    }
                }
            });
        }
        if f.options.format != Format::Tar && (!f.inputs.is_empty() || !editing) {
            ui.horizontal(|ui| {
                ui.label("압축 수준");
                for (level, label) in [(0, "저장만"), (1, "빠르게"), (6, "보통"), (9, "최대")]
                {
                    if f.options.format == Format::Seven && level == 0 {
                        continue;
                    }
                    ui.selectable_value(&mut f.options.level, level, label);
                }
            });
        }
        ui.label(RichText::new("저장 위치").font(font(14., true)));
        edit_path(ui, &mut f.dest, Some(f.options.format));
        if !editing && f.options.format.can_encrypt() {
            secret(ui, &mut f.options.password, "암호 (선택 사항, AES-256)");
        }
        let has_entries = !f.inputs.is_empty()
            || f.excluded.as_ref().is_some_and(|indices| {
                self.doc
                    .as_ref()
                    .is_some_and(|c| indices.len() < c.entries.len())
            });
        let ext_ok = f.options.format.matches_name(&f.dest);
        let exists = !f.dest.is_empty() && Path::new(&f.dest).exists();
        if exists {
            note(ui, "이미 있는 이름입니다. 새 이름을 입력하세요.");
        } else if !f.dest.is_empty() && !ext_ok {
            note(
                ui,
                &format!(
                    "파일 이름 끝에 .{}을 붙이세요.",
                    f.options.format.label().to_lowercase()
                ),
            );
        }
        if finish(ui, "압축 시작", has_entries && ext_ok && !exists, reply) {
            *reply = DialogReply::Submit;
        }
    }

    fn extract_form(&mut self, ui: &mut Ui, f: &mut ExtractPlan, reply: &mut DialogReply) {
        let Some(c) = self.doc.as_deref() else {
            *reply = DialogReply::Close;
            return;
        };
        heading(ui, "압축 풀기");
        ui.add(
            Label::new(
                RichText::new(file_name(&c.path))
                    .font(font(16., true))
                    .color(TEAL),
            )
            .truncate(),
        );
        if let Some(selected) = self.browser.selection() {
            ui.horizontal(|ui| {
                let label = format!("선택 {}개", self.browser.selection_count());
                let subset = f.selected.is_some();
                let choose = ui.selectable_label(subset, label).clicked();
                let all = ui.selectable_label(!subset, "전체 풀기").clicked();
                if ((choose && !subset) || (all && subset))
                    && let Err(error) = f.select(c, choose.then_some(selected))
                {
                    *reply = DialogReply::Next(Dialog::Error(error.to_string(), None));
                }
            });
        }
        note(
            ui,
            &format!("저장할 위치    ·    필요 공간 {}", human(f.info.total)),
        );
        edit_path(ui, &mut f.path, None);
        ui.separator();
        let stem = bz::archive_stem(&c.path);
        let sub = if f.info.single_folder {
            "상위 폴더가 하나라서 폴더를 더 만들지 않습니다.".to_owned()
        } else {
            format!("흩어진 파일을 ‘{stem}’ 폴더 안에 풉니다.")
        };
        ui.radio_value(&mut f.mode, Destination::Smart, "알아서 풀기");
        ui.indent("explain", |ui| note(ui, &sub));
        ui.radio_value(&mut f.mode, Destination::Here, "지정한 위치에 바로 풀기");
        ui.radio_value(
            &mut f.mode,
            Destination::Folder,
            "압축 파일 이름으로 폴더 만들기",
        );
        note(ui, "같은 이름이 있으면 새 항목에 번호를 붙입니다.");
        if finish(ui, "풀기 시작", !f.path.trim().is_empty(), reply) {
            *reply = DialogReply::Submit;
        }
    }

    fn settings_form(&mut self, ui: &mut Ui, enc: &mut Encoding, reply: &mut DialogReply) {
        heading(ui, "설정");
        ui.label(RichText::new("파일명 인코딩").font(font(16., true)));
        ui.horizontal(|ui| {
            for option in [Encoding::Auto, Encoding::Korean, Encoding::Standard] {
                ui.selectable_value(enc, option, option.label());
            }
        });
        note(
            ui,
            "자동은 UTF-8을 먼저 읽고, 오래된 한글 파일명은 CP949로 읽습니다. 설정을 바꾸면 열린 파일의 목록을 다시 읽습니다.",
        );
        if cfg!(windows) {
            ui.separator();
            ui.label(RichText::new("Windows 탐색기").font(font(16., true)));
            note(
                ui,
                "현재 계정의 우클릭 메뉴에 열기, 압축하기, 알아서 풀기, 여기에 풀기, 빵 폴더 만들기를 추가합니다. Windows 11에서는 ‘더 많은 옵션 표시’를 확인하세요.",
            );
            note(
                ui,
                "‘연결 프로그램’ 목록에도 추가합니다. 기본 앱은 바뀌지 않습니다. 실행 파일을 옮기거나 삭제하기 전에 등록을 해제하세요.",
            );
            let installed = bz::shell::installed();
            if button(
                ui,
                if installed {
                    "탐색기 메뉴 해제"
                } else {
                    "탐색기 메뉴 등록"
                },
                false,
            )
            .clicked()
            {
                let result = std::env::current_exe()
                    .map_err(anyhow::Error::from)
                    .and_then(|exe| bz::shell::configure(&exe, !installed));
                *reply = DialogReply::Next(match result {
                    Ok(()) => {
                        let message = if installed {
                            "메뉴를 해제했습니다."
                        } else {
                            "현재 사용자의 메뉴에 등록했습니다. 기본 연결 프로그램은 바꾸지 않았습니다."
                        };
                        Dialog::Info("탐색기 메뉴".into(), message.into())
                    }
                    Err(error) => Dialog::Error(format!("{error:#}"), None),
                });
            }
        }
        if finish(ui, "적용", true, reply) {
            *reply = DialogReply::Submit;
        }
    }
}
