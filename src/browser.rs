use crate::{Action, Art, paint::*};
use breadzip64::{Catalog, Format, human};
use egui::*;
use std::{
    cell::OnceCell,
    collections::{BTreeSet, HashMap},
    sync::Arc,
    time::SystemTime,
};

struct Row {
    name: String,
    size: u64,
    packed: Option<u64>,
    time: Option<SystemTime>,
    date: OnceCell<String>,
    locked: bool,
    dir: bool,
    first: usize,
    others: Vec<usize>,
    ext: String,
}

impl Row {
    fn paint_icon(&self, p: &Painter, art: &Art, center: Pos2) {
        if let Some(id) = if self.dir {
            Some(art.folder(&self.name))
        } else {
            art.archive(&self.name, &self.ext)
        } {
            logo_at(p, id, center, 29.);
        } else {
            let (mark, color) = match &*self.ext {
                "jpg" | "jpeg" | "bmp" | "gif" | "webp" | "png" => {
                    (Mark::Picture, Color32::from_rgb(124, 94, 190))
                }
                "txt" | "docx" | "doc" | "md" | "pdf" | "hwp" => {
                    (Mark::Doc, Color32::from_rgb(51, 113, 188))
                }
                "csv" | "xls" | "xlsx" => (Mark::Table, TEAL),
                "mp3" | "wav" | "mp4" | "mov" => (Mark::Play, Color32::from_rgb(215, 100, 95)),
                _ => (Mark::File, MUTED),
            };
            glyph(p, mark, center, 21., color);
        }
    }

    fn paint(
        &self,
        p: &Painter,
        art: &Art,
        row_rect: Rect,
        columns: &[f32; 6],
        selected: bool,
        hovered: bool,
    ) {
        let left = row_rect.left();
        let cy = row_rect.center().y;
        if selected || hovered {
            p.rect_filled(row_rect, 0, if selected { MINT } else { CLOUD });
        }
        p.line_segment(
            [
                row_rect.left_bottom() + vec2(16., 0.),
                row_rect.right_bottom(),
            ],
            Stroke::new(1.0f32, Color32::from_rgb(238, 241, 244)),
        );
        draw_checked(p, pos2(left + 26., cy), selected);
        self.paint_icon(p, art, pos2(left + 60., cy));
        if self.locked {
            glyph(p, Mark::Lock, pos2(columns[1] - 15., cy), 16., MID);
        }
        clipped(
            p,
            at(left + 81., cy - 17., columns[1] - left - 110., 34.),
            &self.name,
            15.,
            self.dir,
            INK,
        );
        for (idx, num) in [Some(self.size), self.packed].iter().enumerate() {
            text(
                p,
                pos2(columns[idx + 2] - 12., cy),
                Align2::RIGHT_CENTER,
                num.map_or_else(|| "—".into(), human),
                14.,
                false,
                MID,
            );
        }
        let x = columns[3] + 12.;
        if self.size > 0 && self.packed.is_some() {
            let r = ratio(self);
            p.rect_filled(at(x, cy - 2.5, 48., 5.), 3, RULE);
            if r > 0. {
                p.rect_filled(at(x, cy - 2.5, 48. * r.min(1.), 5.), 3, TEAL);
            }
            text(
                p,
                pos2(x + 97., cy),
                Align2::RIGHT_CENTER,
                format!("{:.0}%", r * 100.),
                13.5,
                false,
                MID,
            );
        } else {
            text(
                p,
                pos2(x + 45., cy),
                Align2::CENTER_CENTER,
                "—",
                14.,
                false,
                MUTED,
            );
        }
        text(
            p,
            pos2((columns[4] + columns[5]) * 0.5, cy),
            Align2::CENTER_CENTER,
            self.date.get_or_init(|| date(self.time)),
            13.5,
            false,
            MID,
        );
    }

    fn indices(&self) -> impl Iterator<Item = usize> + '_ {
        std::iter::once(self.first).chain(self.others.iter().copied())
    }

    fn path(&self, dir: &str) -> String {
        if dir.is_empty() {
            self.name.clone()
        } else {
            format!("{dir}/{}", self.name)
        }
    }

    fn include(&mut self, index: usize, entry: &breadzip64::Entry, is_folder_itself: bool) {
        self.others.push(index);
        self.size += entry.size;
        self.locked |= entry.locked;
        if !entry.dir {
            self.packed = self
                .packed
                .zip(entry.packed)
                .and_then(|(a, b)| a.checked_add(b));
        } else if is_folder_itself && entry.modified.is_some() {
            self.time = entry.modified;
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Column {
    #[default]
    Name,
    Size,
    Packed,
    Ratio,
    Modified,
}

const HEADINGS: [(Column, &str); 5] = [
    (Column::Name, "이름"),
    (Column::Size, "원본 크기"),
    (Column::Packed, "압축 크기"),
    (Column::Ratio, "절감률"),
    (Column::Modified, "수정한 날짜"),
];

#[derive(Default)]
pub struct Browser {
    pub selected: Arc<BTreeSet<usize>>,
    pub files: usize,
    pub locked: bool,
    selected_rows: usize,
    selected_bytes: u64,
    dir: String,
    query: String,
    sort: Column,
    reverse: bool,
    rows: Vec<Row>,
    anchor: Option<usize>,
    scroll_to: Option<usize>,
    last_visible: std::ops::Range<usize>,
    pub focus_search: bool,
    revision: u32,
}

fn date(st: Option<SystemTime>) -> String {
    if let Some(dt) = st.and_then(breadzip64::local_time) {
        return format!(
            "{:04}.{:02}.{:02}  {:02}:{:02}",
            dt.year(),
            dt.month() as u8,
            dt.day(),
            dt.hour(),
            dt.minute()
        );
    }
    "—".into()
}

impl Browser {
    pub fn new(c: &Catalog) -> Self {
        let mut browser = Self {
            files: c.files(),
            locked: c.locked(),
            ..Self::default()
        };
        browser.refresh(c);
        browser
    }

    fn refresh(&mut self, c: &Catalog) {
        self.revision = self.revision.wrapping_add(1);
        self.rows.clear();
        self.clear_selection();
        self.last_visible = 0..0;
        let mut folders = HashMap::<&str, usize>::new();
        let needle = self.query.trim().to_lowercase();
        let prefix = if self.dir.is_empty() {
            String::new()
        } else {
            format!("{}/", self.dir)
        };
        for (i, e) in c.entries.iter().enumerate() {
            let Some(path) = e.name.strip_prefix(&prefix) else {
                continue;
            };
            let (name, dir) = if !needle.is_empty() {
                if !path.to_lowercase().contains(&needle) {
                    continue;
                }
                (path, e.dir)
            } else if let Some((top, _)) = path.split_once('/') {
                (top, true)
            } else {
                (path, e.dir)
            };
            if dir {
                if let Some(index) = folders.get(name) {
                    self.rows[*index].include(i, e, path == name);
                    continue;
                }
                folders.insert(name, self.rows.len());
            }
            let ext = if dir {
                String::new()
            } else {
                name.rsplit_once('.')
                    .map_or(String::new(), |(_, x)| x.to_ascii_lowercase())
            };
            self.rows.push(Row {
                name: name.to_owned(),
                dir,
                locked: e.locked,
                size: e.size,
                packed: if e.dir { Some(0) } else { e.packed },
                time: e.modified,
                date: OnceCell::new(),
                first: i,
                others: Vec::new(),
                ext,
            });
        }
        self.sort_rows();
    }

    fn sort_rows(&mut self) {
        self.rows.sort_by_cached_key(|r| r.name.to_lowercase());
        self.rows.sort_by(|a, b| {
            let order = match self.sort {
                Column::Name => std::cmp::Ordering::Equal,
                Column::Size => a.size.cmp(&b.size),
                Column::Packed => a.packed.cmp(&b.packed),
                Column::Ratio => ratio(a).total_cmp(&ratio(b)),
                Column::Modified => a.time.cmp(&b.time),
            };
            b.dir
                .cmp(&a.dir)
                .then(if self.reverse { order.reverse() } else { order })
        });
        if self.sort == Column::Name && self.reverse {
            let n = self.rows.partition_point(|r| r.dir);
            self.rows[..n].reverse();
            self.rows[n..].reverse();
        }
        self.anchor = None;
    }

    pub fn select_all(&mut self) {
        self.selected_rows = self.rows.len();
        self.selected_bytes = self.rows.iter().map(|r| r.size).sum();
        self.selected = Arc::new(self.rows.iter().flat_map(Row::indices).collect());
    }

    pub fn clear_selection(&mut self) {
        self.reset_selected();
        self.anchor = None;
        self.scroll_to = None;
    }

    fn reset_selected(&mut self) {
        Arc::make_mut(&mut self.selected).clear();
        self.selected_rows = 0;
        self.selected_bytes = 0;
    }

    pub fn selection(&self) -> Option<Arc<BTreeSet<usize>>> {
        (!self.selected.is_empty()).then(|| Arc::clone(&self.selected))
    }

    pub fn selection_count(&self) -> usize {
        self.selected_rows
    }

    pub fn selection_size(&self) -> u64 {
        self.selected_bytes
    }

    pub fn move_by_key(&mut self, key: Key) {
        let n = self.rows.len();
        if n == 0 {
            return;
        }
        let index = match key {
            Key::ArrowDown => self.anchor.map_or(0, |i| (i + 1).min(n - 1)),
            Key::ArrowUp => self.anchor.map_or(n - 1, |i| i.saturating_sub(1)),
            Key::Home => 0,
            Key::End => n - 1,
            _ => return,
        };
        self.select(index, Modifiers::NONE);
        if index <= self.last_visible.start || index + 1 >= self.last_visible.end {
            self.scroll_to = Some(index);
        }
    }

    pub fn up(&mut self, c: &Catalog) {
        if self.query.is_empty() {
            self.dir = self
                .dir
                .rsplit_once('/')
                .map_or(String::new(), |(s, _)| s.to_owned());
        }
        self.query.clear();
        self.refresh(c);
    }

    pub fn activate(&mut self, c: &Catalog) -> Option<Action> {
        let i = self.anchor?;
        let row = self.rows.get(i)?;
        if row.dir {
            self.dir = row.path(&self.dir);
            self.query.clear();
            self.refresh(c);
            None
        } else {
            Some(Action::Show(row.first))
        }
    }

    fn select(&mut self, i: usize, modifiers: Modifiers) {
        if !modifiers.command && !modifiers.ctrl {
            self.reset_selected();
        }
        let anchor = self.anchor.filter(|_| modifiers.shift);
        let range = if let Some(anchor) = anchor {
            i.min(anchor)..=i.max(anchor)
        } else {
            self.anchor = Some(i);
            i..=i
        };
        let selected = Arc::make_mut(&mut self.selected);
        for row in &self.rows[range] {
            if !selected.contains(&row.first) {
                selected.extend(row.indices());
                self.selected_rows += 1;
                self.selected_bytes += row.size;
            } else if anchor.is_none() {
                for index in row.indices() {
                    selected.remove(&index);
                }
                self.selected_rows -= 1;
                self.selected_bytes -= row.size;
            }
        }
    }

    fn nav(&mut self, ui: &mut Ui, r: Rect, c: &Catalog, art: &Art) {
        let cy = r.center().y;
        let l = r.left();
        let t = r.top();
        let right = r.right();
        let p = ui.painter().clone();
        let back = if self.dir.is_empty() && self.query.is_empty() {
            Kind::Disabled
        } else {
            Kind::Quiet
        };
        if control(ui, at(l + 12., cy - 16., 34., 32.), "", Mark::Up, back)
            .on_hover_text("상위 폴더  Backspace")
            .clicked()
        {
            self.up(c);
        }
        if control(
            ui,
            at(l + 50., cy - 16., 34., 32.),
            "",
            Mark::Home,
            Kind::Quiet,
        )
        .on_hover_text("처음으로")
        .clicked()
        {
            self.dir.clear();
            self.query.clear();
            self.refresh(c);
        }
        let name = crate::file_name(&c.path);
        let ext = c.path.extension().unwrap_or_default().to_string_lossy();
        if let Some(id) = art.archive(&name, &ext) {
            logo_at(&p, id, pos2(l + 113., cy), 36.)
        } else {
            glyph(&p, Mark::Archive, pos2(l + 113., cy), 23., TEAL);
        }
        let search_w = (r.width() * 0.27).clamp(172., 270.);
        let start = right - search_w - 16.;
        let label = if self.dir.is_empty() {
            name
        } else {
            format!("{name}   /   {}", self.dir.replace('/', "   /   "))
        };
        let label_rect = at(l + 139., cy - 20., start - l - 149., 40.);
        clipped(&p, label_rect, &label, 16., true, INK);
        ui.interact(label_rect, ui.id().with("path"), Sense::hover())
            .on_hover_text(format!("{}\n{}", c.path.display(), self.dir));
        let search = at(start, cy - 17., search_w, 34.);
        p.rect(
            search,
            8,
            CLOUD,
            Stroke::new(1.0f32, RULE),
            StrokeKind::Inside,
        );
        glyph(&p, Mark::Search, pos2(start + 17., cy), 17., MID);
        let resp = ui.put(
            search.shrink2(vec2(32., 4.)),
            TextEdit::singleline(&mut self.query)
                .hint_text("파일명 검색")
                .frame(Frame::NONE)
                .font(font(14., false))
                .desired_width(search_w - 64.),
        );
        if self.focus_search {
            resp.request_focus();
            self.focus_search = false;
        }
        let mut update = resp.changed();
        if !self.query.is_empty()
            && control(
                ui,
                at(right - 46., cy - 14., 28., 28.),
                "",
                Mark::Close,
                Kind::Quiet,
            )
            .clicked()
        {
            self.query.clear();
            update = true;
        }
        if update {
            self.refresh(c);
        }
        rule(&p, pos2(l, t + r.height()), r.right_bottom());
    }

    fn header(&mut self, ui: &mut Ui, head: Rect, columns: &[f32; 6]) {
        let left = head.left();
        let p = ui.painter().clone();
        p.rect_filled(head, 0, CLOUD);
        rule(&p, head.left_top(), head.right_top());
        rule(&p, head.left_bottom(), head.right_bottom());
        let all = !self.rows.is_empty() && self.selected_rows == self.rows.len();
        if checkbox(
            ui,
            pos2(left + 26., head.center().y),
            all,
            ui.id().with("all"),
        ) {
            if all {
                self.clear_selection()
            } else {
                self.select_all()
            }
        }
        for (i, (column, s)) in HEADINGS.into_iter().enumerate() {
            let l = if i == 0 { left + 47. } else { columns[i] };
            let rect = at(l, head.top(), columns[i + 1] - l, head.height());
            let response = ui
                .interact(rect, ui.id().with(("sort", i)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            if response.clicked() {
                self.reverse = self.sort == column && !self.reverse;
                self.sort = column;
                self.sort_rows();
            }
            let mut label = s.to_string();
            if self.sort == column {
                label.push_str(if self.reverse { "  ↓" } else { "  ↑" })
            }
            let x = if i == 0 { l + 3. } else { rect.center().x };
            text(
                &p,
                pos2(x, head.center().y),
                if i == 0 {
                    Align2::LEFT_CENTER
                } else {
                    Align2::CENTER_CENTER
                },
                label,
                13.5,
                true,
                if response.hovered() || self.sort == column {
                    TEAL
                } else {
                    MID
                },
            );
        }
    }

    pub fn show(&mut self, ui: &mut Ui, area: Rect, c: &Catalog, art: &Art) -> Option<Action> {
        let (left, top, w) = (area.left(), area.top(), area.width());
        let p = ui.painter().clone();
        self.nav(ui, at(left, top, w, 58.), c, art);
        let columns = [
            left + 20.,
            area.right() - 493.,
            area.right() - 397.,
            area.right() - 290.,
            area.right() - 168.,
            area.right() - 17.,
        ];
        let head = at(left, top + 58., w, 36.);
        self.header(ui, head, &columns);
        let body = Rect::from_min_max(head.left_bottom() + vec2(0., 1.), area.right_bottom());
        if self.rows.is_empty() {
            let label = if self.query.is_empty() {
                "빈 폴더입니다"
            } else {
                "일치하는 파일이 없습니다"
            };
            text(
                &p,
                body.center(),
                Align2::CENTER_CENTER,
                label,
                17.,
                false,
                MID,
            );
            return None;
        }
        let mut list = ui.new_child(
            UiBuilder::new()
                .max_rect(body)
                .layout(Layout::top_down(Align::Min)),
        );
        list.set_clip_rect(body);
        list.spacing_mut().item_spacing.y = 0.;
        let mut action = None;
        let mut activate = false;
        let n = self.rows.len();
        const ROW_HEIGHT: f32 = 41.;
        let mut scroll = ScrollArea::vertical()
            .id_salt(("entries", self.revision))
            .auto_shrink([false, false]);
        if let Some(index) = self.scroll_to.take() {
            scroll = scroll.vertical_scroll_offset(
                ((index as f32 + 0.5) * ROW_HEIGHT - body.height() * 0.5).max(0.),
            );
        }
        scroll.show_rows(&mut list, ROW_HEIGHT, n, |ui, range| {
            self.last_visible = range.clone();
            for i in range {
                let (row_rect, _) =
                    ui.allocate_exact_size(vec2(w - 12., ROW_HEIGHT), Sense::hover());
                let row_rect = at(left, row_rect.top(), w - 12., ROW_HEIGHT);
                let res = ui
                    .interact(row_rect, ui.id().with(("row", i)), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                let is_box = res
                    .interact_pointer_pos()
                    .is_some_and(|pos| pos.x < left + 41.);
                if res.clicked()
                    || res.double_clicked()
                    || (res.secondary_clicked() && !self.selected.contains(&self.rows[i].first))
                {
                    let mut mods = ui.input(|i| i.modifiers);
                    if is_box {
                        mods.command = true;
                    }
                    self.select(i, mods);
                    if res.double_clicked() && !is_box {
                        activate = true;
                    }
                }
                let row = &self.rows[i];
                let selected = self.selected.contains(&row.first);
                row.paint(
                    ui.painter(),
                    art,
                    row_rect,
                    &columns,
                    selected,
                    res.hovered(),
                );
                res.context_menu(|ui| {
                    if ui
                        .button(if row.dir {
                            "폴더 열기"
                        } else {
                            "미리보기"
                        })
                        .clicked()
                    {
                        self.anchor = Some(i);
                        activate = true;
                        ui.close();
                    }
                    if ui.button("선택 항목 풀기…").clicked() {
                        action = Some(Action::Extract);
                        ui.close();
                    }
                    if ui.button("알아서 풀기").clicked() {
                        action = Some(Action::Smart);
                        ui.close();
                    }
                    if ui.button("경로 복사").clicked() {
                        ui.ctx().copy_text(row.path(&self.dir));
                        ui.close();
                    }
                    if c.format == Format::Zip
                        && !self.locked
                        && ui.button("선택 항목을 뺀 사본…").clicked()
                    {
                        action = Some(Action::Remove);
                        ui.close();
                    }
                });
                res.on_hover_text(format!(
                    "{}\n{} 바이트{}",
                    row.path(&self.dir),
                    row.size,
                    if row.dir {
                        String::new()
                    } else {
                        c.entries[row.first]
                            .crc
                            .map(|crc| format!("\nCRC-32   {crc:08X}"))
                            .unwrap_or_default()
                    }
                ));
            }
        });
        if activate {
            action = self.activate(c);
        }
        action
    }
}

fn ratio(r: &Row) -> f32 {
    if r.size == 0 {
        return 0.;
    }
    (1.0 - r.packed.unwrap_or(r.size) as f64 / r.size as f64).max(0.) as f32
}

fn draw_checked(p: &Painter, center: Pos2, checked: bool) {
    let r = Rect::from_center_size(center, Vec2::splat(16.));
    p.rect(
        r,
        4,
        if checked { TEAL } else { WHITE },
        Stroke::new(
            1.0f32,
            if checked {
                TEAL
            } else {
                Color32::from_rgb(187, 199, 208)
            },
        ),
        StrokeKind::Inside,
    );
    if checked {
        p.add(Shape::line(
            vec![
                center + vec2(-4., 0.),
                center + vec2(-1., 3.),
                center + vec2(5., -3.),
            ],
            Stroke::new(1.8f32, WHITE),
        ));
    }
}

fn checkbox(ui: &mut Ui, center: Pos2, value: bool, id: Id) -> bool {
    draw_checked(ui.painter(), center, value);
    ui.interact(
        Rect::from_center_size(center, Vec2::splat(29.)),
        id,
        Sense::click(),
    )
    .on_hover_cursor(CursorIcon::PointingHand)
    .clicked()
}
