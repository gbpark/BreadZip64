use super::*;
use crate::preview::render_preview;
use breadzip64::Progress;
use egui::{Event, Modifiers, PointerButton, RawInput, Rect, pos2};
use egui_software_backend::{BufferMutRef, ColorFieldOrder, EguiSoftwareRender};
use std::{collections::BTreeSet, fs};

struct Harness {
    app: App,
    ctx: Context,
    sw: EguiSoftwareRender,
    width: usize,
    height: usize,
    frame: u32,
    buffer: Vec<[u8; 4]>,
}

impl Harness {
    fn new(width: usize, height: usize) -> Self {
        let ctx = Context::default();
        let app = App::new(&ctx);
        Self {
            app,
            ctx,
            sw: EguiSoftwareRender::new(ColorFieldOrder::Rgba),
            width,
            height,
            frame: 0,
            buffer: vec![[255; 4]; width * height],
        }
    }

    fn render(&mut self, events: Vec<Event>) {
        self.frame += 1;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(
                pos2(0., 0.),
                vec2(self.width as f32, self.height as f32),
            )),
            time: Some(self.frame as f64 * 0.12),
            events,
            ..Default::default()
        };
        let output = self.ctx.run_ui(input, |ui| self.app.frame(ui));
        let primitives = self.ctx.tessellate(output.shapes, output.pixels_per_point);
        self.sw.render(
            &mut BufferMutRef::new(&mut self.buffer, self.width, self.height),
            &primitives,
            &output.textures_delta,
            output.pixels_per_point,
        );
    }

    fn show(&mut self, s: &str) {
        for _ in 0..3 {
            self.render(vec![]);
        }
        if let Ok(dir) = std::env::var("BREADZIP_SCREENSHOTS") {
            fs::create_dir_all(&dir).unwrap();
            image::save_buffer(
                Path::new(&dir).join(format!("{s}.png")),
                self.buffer.as_flattened(),
                self.width as u32,
                self.height as u32,
                image::ColorType::Rgba8,
            )
            .unwrap();
        }
    }

    fn click(&mut self, x: f32, y: f32) {
        let pos = pos2(x, y);
        for pressed in [true, false] {
            self.render(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::default(),
                },
            ]);
        }
    }

    fn finish_job(&mut self) {
        let end = std::time::Instant::now() + Duration::from_secs(15);
        while self.app.job.is_some() {
            assert!(std::time::Instant::now() < end, "GUI task timeout");
            self.app.poll(&self.ctx);
            std::thread::yield_now();
        }
    }

    fn load(&mut self, c: Catalog) {
        self.app.browser = Browser::new(&c);
        self.app.doc = Some(Arc::new(c));
        self.app.dialog = None;
    }
}

fn fixture(dir: &Path) -> Catalog {
    let mut inputs = vec![];
    for (i, name) in [
        "사진",
        "작업 문서",
        "여름 산책.jpg",
        "사용 안내.txt",
        "기록.csv",
        "보관함.zip",
        "테스트.egg",
        "폴더 목록.md",
        "초안.hwp",
    ]
    .iter()
    .enumerate()
    {
        let path = dir.join(name);
        if i < 2 {
            fs::create_dir(&path).unwrap();
            fs::write(path.join("설명.txt"), "설명").unwrap();
        } else {
            fs::write(&path, format!("테스트 항목 {name}\n").repeat(i * 35)).unwrap();
        }
        inputs.push(path);
    }
    let dest = dir.join("추억의 자료.zip");
    bz::pack(
        &dest,
        &inputs,
        &Default::default(),
        None,
        &Progress::default(),
    )
    .unwrap();
    bz::catalog(&dest, Encoding::Auto, "", &Progress::default()).unwrap()
}

#[test]
fn screen_and_interactions() {
    let tmp = tempfile::tempdir().unwrap();
    let mut h = Harness::new(1010, 657);
    h.show("start");
    h.click(915., 635.);
    assert!(matches!(h.app.dialog, Some(Dialog::Bread(0))));
    h.show("bread");
    h.click(340., 185.);
    assert!(matches!(h.app.dialog, Some(Dialog::Bread(1))));
    h.app.dialog = None;
    h.render(vec![Event::PointerGone]);
    h.render(vec![]);
    h.click(214., 37.);
    assert!(matches!(h.app.dialog, Some(Dialog::Compose(_))));
    h.show("new");
    let c = fixture(tmp.path());
    h.load(c);
    h.render(vec![Event::PointerGone]);
    h.show("archive");
    h.click(120., 194.);
    assert_eq!(h.app.browser.selected.len(), 2);
    assert_eq!(h.app.browser.selection_count(), 1);
    h.show("selected");
    h.click(474., 37.);
    assert!(matches!(h.app.dialog, Some(Dialog::Extract(_))));
    h.show("extract");
    h.click(711., 520.);
    h.finish_job();
    assert!(matches!(h.app.dialog, Some(Dialog::Complete(_))));
    assert_eq!(
        fs::read_to_string(tmp.path().join("사진 (2)/설명.txt")).unwrap(),
        "설명"
    );
    assert!(!tmp.path().join("작업 문서 (2)").exists());
    h.show("complete");
    h.app.dialog = None;
    h.app.action(&h.ctx, Action::Settings);
    h.show("settings");
    h.app.dialog = None;
    h.app.action(&h.ctx, Action::About);
    h.show("about");
    h.click(711., 438.);
    assert!(h.app.dialog.is_none());
    h.app
        .compose(vec!["자료/보고서.txt".into(), "자료/사진".into()]);
    h.show("pack");
    h.app.dialog = None;
    h.app.action(&h.ctx, Action::Close);
    h.show("closed");
    assert!(h.app.doc.is_none());
}

#[test]
fn compact() {
    let tmp = tempfile::tempdir().unwrap();
    let mut h = Harness::new(790, 508);
    h.show("small");
    h.app.action(&h.ctx, Action::Bread);
    h.show("small-bread");
    h.load(fixture(tmp.path()));
    h.show("small-list");
    h.app.action(&h.ctx, Action::New);
    h.show("small-pack");
    h.app.dialog = None;
    h.app.action(&h.ctx, Action::About);
    assert!(matches!(h.app.dialog, Some(Dialog::About)));
    h.show("small-about");
}

#[test]
fn artwork_and_windows_icon_mapping() {
    let ctx = Context::default();
    let a = Art::new(&ctx);
    let mut ids = std::collections::HashSet::from([a.main()]);
    for ext in "001 ace alz arc arj b64 bh bz cab ear enc gz ha ice jar lha lzh mim mime pak pk_ pk3 rar tar tgz uu uue war wal wsz xxe z zip zoo iso tbz 7z 7z.001 egg".split_whitespace() {
        assert!(ids.insert(a.by_ext(ext).unwrap()));
    }
    for (i, label) in bz::shell::FOLDERS.iter().enumerate() {
        assert_eq!(a.folder(label), a.folder_at(i));
        assert!(ids.insert(a.folder_at(i)));
    }
    for i in 0..9 {
        assert!(ids.insert(a.toolbar(i, false)));
        assert!(ids.insert(a.toolbar(i, true)));
    }
    assert_eq!(ids.len(), 99);
    assert_eq!(paint::icon().width, 48);
    assert_eq!(bz::shell::FOLDERS.len(), 41);
    assert_eq!(bz::shell::FOLDERS[1], "붕어빵");
    assert_eq!(a.folder("붕어빵 (2)"), a.folder_at(1));
    assert_eq!(a.archive("빵집.7z.001", "001"), a.by_ext("7z.001"));
}

#[test]
fn drop_pack_search_and_preview() {
    let tmp = tempfile::tempdir().unwrap();
    let input = tmp.path().join("정리할 자료.txt");
    fs::write(&input, "한글 미리보기").unwrap();
    let mut h = Harness::new(1010, 657);
    h.app.accept(&h.ctx, vec![input.clone()], false);
    let Some(Dialog::Compose(f)) = h.app.dialog.take() else {
        panic!("expected a pack form")
    };
    assert_eq!(f.inputs, vec![input]);
    let output = PathBuf::from(&f.dest);
    h.app.begin(&h.ctx, Task::Pack(f));
    h.finish_job();
    assert!(output.is_file());
    assert_eq!(h.app.doc.as_ref().unwrap().files(), 1);
    h.render(vec![]);
    h.render(vec![]);
    h.click(835., 108.);
    h.render(vec![Event::Text("없는 이름".into())]);
    h.app.browser.select_all();
    assert!(h.app.browser.selected.is_empty());
    h.app.browser.up(h.app.doc.as_deref().unwrap());
    h.app.browser.move_by_key(egui::Key::ArrowDown);
    assert_eq!(h.app.browser.selected.len(), 1);
    h.app.action(&h.ctx, Action::Show(0));
    h.finish_job();
    assert!(matches!(&h.app.dialog, Some(Dialog::Text(_, s)) if s == "한글 미리보기"));
    h.show("text");
}

#[test]
fn preview_known_inputs() {
    let data = art::MAIN.to_vec();
    assert!(matches!(
        render_preview("icon.png", data).unwrap(),
        PreviewData::Image(_)
    ));
    assert!(render_preview("binary", vec![83, 0, 64, 0]).is_err());
    let mut data = vec![0xff, 0xfe];
    data.extend("한글".encode_utf16().flat_map(u16::to_le_bytes));
    assert!(matches!(
        render_preview("읽기.txt", data).unwrap(),
        PreviewData::Text(s) if s == "한글"
    ));
    let (k, _, _) = encoding_rs::EUC_KR.encode("오래된 파일");
    assert!(matches!(
        render_preview("옛날.txt", k.to_vec()).unwrap(),
        PreviewData::Text(s) if s == "오래된 파일"
    ));
}

#[test]
fn large_folder_has_a_64_bit_selection() {
    let entries = [
        ("백업/첫째.bin", 64_u64 << 30),
        ("백업/둘째.bin", 65_u64 << 30),
        ("안내.txt", 47),
    ]
    .into_iter()
    .map(|(name, size)| bz::Entry {
        name: name.to_owned(),
        size,
        packed: Some(size / 2),
        dir: false,
        modified: None,
        locked: false,
        crc: None,
    })
    .collect();
    let mut h = Harness::new(1010, 657);
    h.load(Catalog {
        path: "자료.zip".into(),
        format: Format::Zip,
        entries,
        total: (129_u64 << 30) + 47,
        packed: (129_u64 << 29) + 23,
        modified: None,
        encoding: Encoding::Auto,
    });
    h.app.browser.move_by_key(egui::Key::ArrowDown);
    assert_eq!(h.app.browser.selection_count(), 1);
    h.show("large-folder");
    h.app.action(&h.ctx, Action::Extract);
    h.show("large-selection");
    let Some(Dialog::Extract(plan)) = &h.app.dialog else {
        panic!("missing extraction dialog")
    };
    let ids = plan.selected.as_ref().unwrap();
    assert_eq!(ids.as_ref(), &BTreeSet::from([0, 1]));
    assert!(Arc::ptr_eq(ids, &h.app.browser.selected));
    assert_eq!(plan.info.total, 129_u64 << 30);
    let c = h.app.doc.as_ref().unwrap();
    assert_eq!(
        ids.iter().map(|&i| c.entries[i].size).sum::<u64>(),
        129_u64 << 30
    );
}

#[test]
fn select_last_item_in_large_archive() {
    let mut h = Harness::new(1010, 657);
    let archive = std::env::var_os("BREADZIP_TEST_LARGE_ZIP");
    let catalog = if let Some(file) = &archive {
        bz::catalog(Path::new(file), Encoding::Auto, "", &Progress::default()).unwrap()
    } else {
        Catalog {
            path: "대용량.zip".into(),
            format: Format::Zip,
            entries: (0..250_001)
                .map(|i| bz::Entry {
                    name: format!("document-{i:06}.txt"),
                    size: if i == 250_000 { 36 } else { 0 },
                    dir: false,
                    packed: None,
                    modified: None,
                    locked: false,
                    crc: None,
                })
                .collect(),
            total: 36,
            packed: 28_500_248,
            modified: None,
            encoding: Encoding::Auto,
        }
    };
    h.load(catalog);
    assert_eq!(h.app.browser.files, 250_001);
    h.show("many-files");
    h.app.browser.move_by_key(egui::Key::End);
    assert_eq!(*h.app.browser.selected, BTreeSet::from([250_000]));
    assert_eq!(h.app.browser.selection_size(), 36);
    h.show("many-last");
    if archive.is_some() {
        let c = h.app.doc.as_deref().unwrap();
        let item = bz::preview(c, 250_000, "", &Progress::default()).unwrap();
        assert_eq!(item, "정상적으로 복원했습니다.\n".as_bytes());
        let folder = tempfile::tempdir().unwrap();
        let result = bz::extract(
            c,
            folder.path(),
            Destination::Here,
            Some(&h.app.browser.selected),
            "",
            &Progress::default(),
        )
        .unwrap();
        assert_eq!(result.files, 1);
        assert_eq!(
            fs::read(folder.path().join("document-250000.txt")).unwrap(),
            item
        );
    }
    h.app.browser.select_all();
    assert_eq!(h.app.browser.selection_count(), 250_001);
    assert_eq!(h.app.browser.selection_size(), 36);
    h.show("many-selected");
    h.app.browser.clear_selection();
    assert_eq!(h.app.browser.selection_count(), 0);
    assert_eq!(h.app.browser.selection_size(), 0);
}

#[test]
fn adding_repeated_inputs_keeps_first_seen_order() {
    let mut form = PackForm::new(vec!["z.txt".into(), "a.txt".into(), "z.txt".into()]);
    form.add(vec!["z.txt".into(), "y.txt".into(), "y.txt".into()]);
    assert_eq!(form.inputs, ["z.txt", "a.txt", "y.txt"].map(PathBuf::from));
}

#[test]
fn many_individual_inputs_can_be_displayed() {
    let mut h = Harness::new(1010, 657);
    let inputs = (0..250_001)
        .map(|i| PathBuf::from(format!("작업/{i:06}.txt")))
        .collect();
    h.app.compose(inputs);
    h.show("many-inputs");
    let Some(Dialog::Compose(form)) = &h.app.dialog else {
        panic!("missing input dialog");
    };
    assert_eq!(form.inputs.len(), 250_001);
    assert_eq!(form.inputs.last().unwrap(), Path::new("작업/250000.txt"));
}

#[test]
fn sorting_keeps_the_selected_folder() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::new(1010, 657);
    h.load(fixture(dir.path()));
    h.render(vec![]);
    h.render(vec![]);
    h.click(120., 194.);
    let selected = h.app.browser.selection().unwrap();
    assert_eq!(selected.len(), 2);
    h.click(130., 154.);
    assert!(Arc::ptr_eq(&selected, &h.app.browser.selected));
    h.click(26., 236.);
    assert!(h.app.browser.selected.is_empty());
    assert_eq!(h.app.browser.selection_count(), 0);
    assert_eq!(h.app.browser.selection_size(), 0);
    assert_eq!(selected.len(), 2);
}

#[test]
fn zip_copy_reuses_the_selection_without_modifying_the_original() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::new(1010, 657);
    let original = fixture(dir.path());
    let path = original.path.clone();
    let count = original.entries.len();
    h.load(original);
    h.app.browser.move_by_key(egui::Key::Home);
    h.app.action(&h.ctx, Action::Remove);
    let Some(Dialog::Compose(form)) = h.app.dialog.take() else {
        panic!("missing ZIP copy dialog")
    };
    let excluded = form.excluded.as_ref().unwrap();
    assert!(Arc::ptr_eq(excluded, &h.app.browser.selected));
    let remaining = count - excluded.len();
    h.app.begin(&h.ctx, Task::Pack(form));
    h.finish_job();
    let copy = h.app.doc.as_ref().unwrap();
    assert_ne!(copy.path, path);
    assert_eq!(copy.entries.len(), remaining);
    let original = bz::catalog(&path, Encoding::Auto, "", &Progress::default()).unwrap();
    assert_eq!(original.entries.len(), count);
}

#[test]
fn password_retry_reopens_the_selected_entry() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("한글.zip");
    let input = dir.path().join("암호.txt");
    fs::write(&input, "반갑습니다").unwrap();
    let options = bz::PackOptions {
        password: "fixture".into(),
        ..Default::default()
    };
    bz::pack(&path, &[input], &options, None, &Progress::default()).unwrap();
    let mut h = Harness::new(1010, 657);
    h.load(bz::catalog(&path, Encoding::Auto, "", &Progress::default()).unwrap());
    h.app.action(&h.ctx, Action::Show(0));
    assert!(matches!(h.app.dialog, Some(Dialog::Password(_, _, false))));
    h.app.start(&h.ctx, Task::Preview(0), "wrong".into());
    h.finish_job();
    let Some(Dialog::Password(task, _, true)) = h.app.dialog.take() else {
        panic!("missing password retry")
    };
    h.app.start(&h.ctx, task, options.password);
    h.finish_job();
    assert!(
        matches!(&h.app.dialog, Some(Dialog::Text(name, text)) if name == "암호.txt" && text == "반갑습니다")
    );
}
