use crate::{Action, App, Task, paint::*};
use breadzip64::{Format, human};
use egui::*;

impl App {
    pub(super) fn keys(&mut self, ctx: &Context) {
        if Popup::is_any_open(ctx) {
            return;
        }
        let key = |k| ctx.input(|i| i.key_pressed(k));
        let cmd = ctx.input(|i| i.modifiers.command || i.modifiers.ctrl);
        if cmd && key(Key::O) {
            self.action(ctx, Action::Open);
            return;
        }
        if cmd && key(Key::N) {
            self.action(ctx, Action::New);
            return;
        }
        if key(Key::F1) {
            self.action(ctx, Action::About);
            return;
        }
        if let Some(c) = self.doc.as_ref() {
            if cmd && key(Key::F) {
                self.browser.focus_search = true;
                return;
            }
            if ctx.egui_wants_keyboard_input() {
                return;
            }
            if cmd && key(Key::A) {
                self.browser.select_all();
            }
            if key(Key::Escape) {
                self.browser.clear_selection();
            }
            for k in [Key::ArrowDown, Key::ArrowUp, Key::Home, Key::End] {
                if key(k) {
                    self.browser.move_by_key(k);
                }
            }
            if key(Key::Backspace) {
                self.browser.up(c);
            }
            let action = if key(Key::Enter) || key(Key::Space) {
                self.browser.activate(c)
            } else if key(Key::F4) || (cmd && key(Key::E)) {
                Some(Action::Extract)
            } else if cmd && key(Key::T) {
                Some(Action::Test)
            } else if cmd && key(Key::W) {
                Some(Action::Close)
            } else if key(Key::Delete) {
                Some(Action::Remove)
            } else {
                None
            };
            if let Some(a) = action {
                self.action(ctx, a);
            }
        }
    }

    pub(super) fn surface(&mut self, ui: &mut Ui) -> Option<Action> {
        let r = ui.max_rect();
        let p = ui.painter().clone();
        let mut action = self.toolbar(ui, r);
        let doc = self.doc.clone();
        let bottom = if doc.is_some() { 66. } else { 42. };
        let body = Rect::from_min_max(
            r.left_top() + vec2(0., 81.),
            r.right_bottom() - vec2(0., bottom),
        );
        if let Some(c) = doc.as_ref() {
            if let Some(a) = self.browser.show(ui, body, c, &self.art) {
                action = Some(a);
            }
        } else if let Some(a) = self.empty(ui, body) {
            action = Some(a);
        }
        let status = Rect::from_min_max(body.left_bottom(), r.right_bottom());
        p.rect_filled(status, 0, CLOUD);
        rule(&p, status.left_top(), status.right_top());
        let cx = status.left() + 20.;
        let cy = status.center().y;
        let right = status.right() - 17.;
        if let Some(c) = doc {
            let selected = &self.browser.selected;
            let has = !selected.is_empty();
            let (info, detail) = if has {
                let amount = self.browser.selection_size();
                (
                    format!(
                        "{}개 선택  ·  {}",
                        self.browser.selection_count(),
                        human(amount)
                    ),
                    "Esc 키로 선택 해제".into(),
                )
            } else {
                let s = if self.message.is_empty() {
                    format!("{}   ·   파일 {}개", c.format.label(), self.browser.files)
                } else {
                    self.message.clone()
                };
                (
                    s,
                    format!("원본 {}    /    압축 {}", human(c.total), human(c.packed)),
                )
            };
            let end = right - 330.;
            clipped(&p, at(cx, cy - 23., end - cx, 21.), &info, 15., true, INK);
            clipped(
                &p,
                at(cx, cy + 1., end - cx, 21.),
                &detail,
                13.5,
                false,
                MID,
            );
            let mut x = right;
            if control(
                ui,
                at(x - 145., cy - 19., 145., 38.),
                "알아서 풀기",
                Mark::Extract,
                Kind::Primary,
            )
            .on_hover_text(concat!(
                "현재 압축 파일이 있는 곳에 풉니다. ",
                "이미 폴더 하나로 묶여 있으면 같은 이름의 폴더를 또 만들지 않습니다."
            ))
            .clicked()
            {
                action = Some(Action::Smart);
            }
            x -= 154.;
            if control(
                ui,
                at(x - 125., cy - 19., 125., 38.),
                if has {
                    "선택 풀기"
                } else {
                    "폴더 지정"
                },
                Mark::Folder,
                Kind::White,
            )
            .clicked()
            {
                action = Some(Action::Extract);
            }
            x -= 134.;
            if self.last_dir.is_some()
                && control(
                    ui,
                    at(x - 38., cy - 19., 38., 38.),
                    "",
                    Mark::Open,
                    Kind::White,
                )
                .on_hover_text("결과 폴더 열기")
                .clicked()
            {
                action = Some(Action::Folder);
            }
        } else {
            if self.message.is_empty() {
                text(
                    &p,
                    pos2(cx, cy),
                    Align2::LEFT_CENTER,
                    "ZIP  ·  7Z  ·  ALZ  ·  EGG  ·  RAR  ·  TAR  ·  GZ  ·  BZ2  ·  XZ",
                    13.5,
                    true,
                    MID,
                );
            } else {
                clipped(
                    &p,
                    at(cx, cy - 14., r.width() - 220., 28.),
                    &self.message,
                    14.,
                    false,
                    TEAL,
                );
            }
            if control(
                ui,
                at(right - 146., cy - 16., 146., 32.),
                "빵 폴더 만들기",
                Mark::Folder,
                Kind::Quiet,
            )
            .clicked()
            {
                action = Some(Action::Bread)
            }
        }
        if ui.input(|i| !i.raw.hovered_files.is_empty()) && self.dialog.is_none() {
            let overlay = ui
                .ctx()
                .layer_painter(LayerId::new(Order::Foreground, Id::new("dropping")));
            overlay.rect_filled(r, 0, Color32::from_rgba_unmultiplied(235, 250, 246, 240));
            overlay.rect_stroke(
                r.shrink(17.),
                14,
                Stroke::new(2.0f32, TEAL),
                StrokeKind::Inside,
            );
            text(
                &overlay,
                r.center(),
                Align2::CENTER_CENTER,
                "여기에 놓으세요",
                25.,
                true,
                TEAL,
            );
        }
        action
    }

    fn toolbar(&self, ui: &mut Ui, r: Rect) -> Option<Action> {
        use Action::*;
        let p = ui.painter().clone();
        let l = r.left();
        let right = r.right();
        let y = r.top();
        p.rect_filled(at(l, y, r.width(), 80.), 0, WHITE);
        let mut action = None;
        let brand = at(l + 13., y + 10., 139., 60.);
        logo_at(&p, self.art.main(), pos2(l + 42., y + 40.), 48.);
        text(
            &p,
            pos2(l + 74., y + 39.),
            Align2::LEFT_CENTER,
            "빵집",
            23.,
            true,
            INK,
        );
        text(
            &p,
            pos2(l + 117., y + 39.),
            Align2::LEFT_CENTER,
            "64",
            21.,
            true,
            TEAL,
        );
        if ui
            .interact(brand, ui.id().with("about"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text("빵집 64 정보 · F1")
            .clicked()
        {
            action = Some(About)
        }
        rule(&p, pos2(l + 158., y + 19.), pos2(l + 158., y + 61.));
        let mut x = l + 169.;
        let opened = self.doc.is_some();
        let edit = self
            .doc
            .as_ref()
            .is_some_and(|c| c.format == Format::Zip && !self.browser.locked);
        let items = [
            (New, "새 압축", true, "새 압축 파일 만들기  Ctrl+N"),
            (Open, "열기", true, "압축 파일 열기  Ctrl+O"),
            (Close, "닫기", opened, "현재 파일 닫기  Ctrl+W"),
            (
                Extract,
                "압축 풀기",
                opened,
                "풀 위치와 방식을 선택합니다  F4",
            ),
            (Add, "추가", edit, "ZIP 사본에 파일이나 폴더 추가"),
            (
                Remove,
                "빼기",
                edit && !self.browser.selected.is_empty(),
                "선택 항목을 제외한 ZIP 사본 저장  Delete",
            ),
            (Test, "검사", opened, "전체 파일 검사  Ctrl+T"),
            (Settings, "설정", true, "탐색기 메뉴와 한글 파일명 설정"),
            (Exit, "종료", true, "빵집 64 종료"),
        ];
        let width = ((r.width() - 191.) / items.len() as f32).clamp(61., 88.);
        for (i, (a, label, enabled, tip)) in items.into_iter().enumerate() {
            if i == 7 {
                x = right - width * 2. - 12.;
                rule(&p, pos2(x - 5., y + 22.), pos2(x - 5., y + 58.));
            }
            let rect = at(x + 2., y + 7., width - 4., 65.);
            let mut res = ui.interact(
                rect,
                ui.id().with(("tool", i)),
                if enabled {
                    Sense::click()
                } else {
                    Sense::hover()
                },
            );
            if enabled {
                res = res.on_hover_cursor(CursorIcon::PointingHand);
            }
            let hot = (res.hovered() || res.has_focus()) && enabled;
            if hot {
                p.rect_filled(rect, 9, MINT);
            }
            let center = pos2(rect.center().x, y + 29.);
            p.image(
                self.art.toolbar(i, hot),
                Rect::from_center_size(center, Vec2::splat(36.)),
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                if enabled {
                    WHITE
                } else {
                    WHITE.gamma_multiply(0.5)
                },
            );
            let color = if !enabled {
                Color32::from_rgb(150, 162, 173)
            } else if hot {
                DEEP
            } else {
                INK
            };
            text(
                &p,
                pos2(center.x, y + 56.),
                Align2::CENTER_CENTER,
                label,
                14.,
                true,
                color,
            );
            if enabled && res.clicked() {
                action = Some(a);
            }
            res.on_hover_text(tip);
            x += width;
        }
        rule(&p, pos2(l, y + 80.), pos2(right, y + 80.));
        action
    }

    fn empty(&mut self, ui: &mut Ui, r: Rect) -> Option<Action> {
        let p = ui.painter().clone();
        let mut action = None;
        let has_recent = !self.recent.is_empty();
        let area = r.shrink2(vec2(24., 21.));
        p.rect(
            area,
            15,
            Color32::from_rgb(252, 253, 253),
            Stroke::new(1.0f32, RULE),
            StrokeKind::Inside,
        );
        let c = area.center() - vec2(0., if has_recent { 29. } else { 5. });
        for (ext, x, y) in [
            ("alz", -118., -64.),
            ("7z", -61., -83.),
            ("zip", 0., -91.),
            ("rar", 61., -83.),
            ("egg", 118., -64.),
        ] {
            logo_at(&p, self.art.by_ext(ext).unwrap(), c + vec2(x, y), 48.);
        }
        text(
            &p,
            c - vec2(0., 4.),
            Align2::CENTER_CENTER,
            "압축 파일을 여기에 놓으세요",
            26.,
            true,
            INK,
        );
        text(
            &p,
            c + vec2(0., 32.),
            Align2::CENTER_CENTER,
            "일반 파일이나 폴더를 놓으면 새 압축 파일을 만듭니다.",
            16.,
            false,
            MID,
        );
        if control(
            ui,
            at(c.x - 175., c.y + 67., 174., 45.),
            "압축 파일 열기",
            Mark::Open,
            Kind::Primary,
        )
        .on_hover_text("Ctrl+O")
        .clicked()
        {
            action = Some(Action::Open);
        }
        if control(
            ui,
            at(c.x + 10., c.y + 67., 165., 45.),
            "새 압축 만들기",
            Mark::New,
            Kind::White,
        )
        .on_hover_text("Ctrl+N")
        .clicked()
        {
            action = Some(Action::New);
        }
        if let Some(path) = self.recent.first() {
            let name = crate::file_name(path);
            let rect = at(c.x - 184., c.y + 127., 368., 34.);
            let resp = ui
                .interact(rect, ui.id().with("recent"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            text(
                &p,
                pos2(rect.left(), rect.center().y),
                Align2::LEFT_CENTER,
                "최근 파일",
                13.5,
                false,
                MUTED,
            );
            clipped(
                &p,
                at(rect.left() + 64., rect.top(), 301., 34.),
                &name,
                14.,
                true,
                TEAL,
            );
            if resp.on_hover_text(path.display().to_string()).clicked() {
                self.start(ui.ctx(), Task::Open(path.clone(), None), String::new());
            }
        }
        action
    }
}
