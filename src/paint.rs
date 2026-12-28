use egui::*;
use std::sync::Arc;

pub const INK: Color32 = Color32::from_rgb(31, 44, 56);
pub const MID: Color32 = Color32::from_rgb(89, 105, 122);
pub const MUTED: Color32 = Color32::from_rgb(124, 138, 151);
pub const RULE: Color32 = Color32::from_rgb(222, 228, 233);
pub const TEAL: Color32 = Color32::from_rgb(13, 109, 98);
pub const DEEP: Color32 = Color32::from_rgb(9, 87, 80);
pub const MINT: Color32 = Color32::from_rgb(226, 245, 238);
pub const CLOUD: Color32 = Color32::from_rgb(247, 249, 251);
pub const WHITE: Color32 = Color32::WHITE;
pub const RED: Color32 = Color32::from_rgb(179, 62, 40);

pub fn font(size: f32, bold: bool) -> FontId {
    if bold {
        FontId::new(size, FontFamily::Name("semibold".into()))
    } else {
        FontId::proportional(size)
    }
}

pub fn style(ctx: &Context) {
    ctx.set_theme(Theme::Light);
    ctx.set_visuals(Visuals::light());
    let mut fonts = FontDefinitions::default();
    for (key, ttf) in [
        (
            "regular",
            include_bytes!("../assets/Pretendard-Regular.ttf").as_slice(),
        ),
        (
            "semibold",
            include_bytes!("../assets/Pretendard-SemiBold.ttf").as_slice(),
        ),
    ] {
        fonts
            .font_data
            .insert(key.into(), Arc::new(FontData::from_static(ttf)));
    }
    let family = fonts.families.get_mut(&FontFamily::Proportional).unwrap();
    family.insert(0, "regular".into());
    let mut bold = family.clone();
    bold[0] = "semibold".into();
    fonts
        .families
        .insert(FontFamily::Name("semibold".into()), bold);
    fonts
        .families
        .get_mut(&FontFamily::Monospace)
        .unwrap()
        .push("regular".into());
    ctx.set_fonts(fonts);
    ctx.global_style_mut(|s| {
        s.text_styles.insert(TextStyle::Body, font(15., false));
        s.text_styles.insert(TextStyle::Button, font(15., true));
        s.text_styles.insert(TextStyle::Heading, font(21., true));
        s.text_styles.insert(TextStyle::Small, font(13., false));
        s.spacing.item_spacing = vec2(8., 9.);
        s.spacing.button_padding = vec2(12., 7.);
        s.spacing.interact_size = vec2(34., 32.);
        s.visuals.panel_fill = WHITE;
        s.visuals.window_fill = WHITE;
        s.visuals.extreme_bg_color = CLOUD;
        s.visuals.override_text_color = Some(INK);
        s.visuals.window_stroke = Stroke::new(1.0f32, RULE);
        s.visuals.window_corner_radius = CornerRadius::same(14);
        s.visuals.selection.bg_fill = Color32::from_rgb(187, 231, 219);
        s.visuals.selection.stroke = Stroke::new(1.0f32, DEEP);
        s.visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(240, 244, 247);
        s.visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(221, 237, 232);
        s.visuals.widgets.hovered.bg_stroke = Stroke::new(1.0f32, TEAL);
        s.visuals.widgets.inactive.bg_stroke = Stroke::new(1.0f32, RULE);
        s.visuals.widgets.active.bg_stroke = Stroke::new(1.0f32, TEAL);
        s.visuals.hyperlink_color = TEAL;
    });
}

pub fn icon() -> IconData {
    let im = image::load_from_memory(crate::art::MAIN)
        .unwrap()
        .to_rgba8();
    IconData {
        width: im.width(),
        height: im.height(),
        rgba: im.into_raw(),
    }
}

pub fn logo_at(p: &Painter, id: TextureId, center: Pos2, d: f32) {
    p.image(
        id,
        Rect::from_center_size(center, Vec2::splat(d)),
        Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
        WHITE,
    );
}

pub fn text(
    p: &Painter,
    at: Pos2,
    align: Align2,
    s: impl ToString,
    size: f32,
    bold: bool,
    color: Color32,
) {
    p.text(at, align, s, font(size, bold), color);
}

pub fn clipped(p: &Painter, rect: Rect, value: &str, size: f32, bold: bool, color: Color32) {
    if rect.width() < 1. {
        return;
    }
    let mut job =
        egui::text::LayoutJob::simple_singleline(value.to_owned(), font(size, bold), color);
    job.wrap.max_width = rect.width();
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let galley = p.layout_job(job);
    p.galley(
        pos2(rect.left(), rect.center().y - galley.size().y * 0.5),
        galley,
        color,
    );
}

pub fn at(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}

pub fn rule(p: &Painter, a: Pos2, b: Pos2) {
    p.line_segment([a, b], Stroke::new(1.0f32, RULE));
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mark {
    Open,
    New,
    Extract,
    Up,
    File,
    Folder,
    Search,
    Close,
    Lock,
    Archive,
    Picture,
    Doc,
    Table,
    Play,
    Home,
}

pub fn glyph(p: &Painter, m: Mark, c: Pos2, d: f32, color: Color32) {
    use Mark::*;
    let k = d / 24.;
    let pt = |x: f32, y: f32| c + vec2(x - 12., y - 12.) * k;
    let line = Stroke::new((k * 1.95).max(1.25), color);
    let poly = |v: &[(f32, f32)]| {
        p.add(Shape::line(
            v.iter().map(|&(x, y)| pt(x, y)).collect(),
            line,
        ));
    };
    let rect = |x, y, w: f32, h: f32| {
        p.rect_stroke(
            Rect::from_min_size(pt(x, y), vec2(w * k, h * k)),
            2.,
            line,
            StrokeKind::Middle,
        );
    };
    let circle = |x, y, r: f32| {
        p.circle_stroke(pt(x, y), r * k, line);
    };
    match m {
        Open | Folder => {
            poly(&[
                (2., 19.),
                (2., 5.),
                (3., 4.),
                (9., 4.),
                (11., 6.),
                (20., 6.),
                (21., 7.),
                (21., 10.),
            ]);
            if m == Open {
                poly(&[(2., 19.), (5., 10.), (23., 10.), (20., 19.), (2., 19.)])
            } else {
                poly(&[(21., 10.), (21., 19.), (2., 19.)]);
                poly(&[(2., 9.), (21., 9.)])
            }
        }
        Archive | New | File | Doc | Table => {
            poly(&[
                (4., 21.),
                (4., 3.),
                (14., 3.),
                (20., 9.),
                (20., 21.),
                (4., 21.),
            ]);
            poly(&[(14., 3.), (14., 9.), (20., 9.)]);
            match m {
                New => {
                    poly(&[(8., 14.), (16., 14.)]);
                    poly(&[(12., 10.), (12., 18.)]);
                }
                Doc => {
                    for y in [12., 16.] {
                        poly(&[(8., y), (16., y)])
                    }
                }
                Table => {
                    rect(8., 11., 8., 6.);
                    poly(&[(12., 11.), (12., 17.)]);
                }
                Archive => {
                    for y in [6., 9., 12.] {
                        poly(&[(8., y), (11., y)])
                    }
                    rect(8., 14., 3., 3.);
                }
                _ => (),
            }
        }
        Extract => {
            poly(&[(12., 2.), (12., 14.)]);
            poly(&[(7., 9.), (12., 14.), (17., 9.)]);
            poly(&[(3., 13.), (3., 20.), (21., 20.), (21., 13.)]);
        }
        Up => {
            poly(&[(5., 11.), (12., 4.), (19., 11.)]);
            poly(&[(12., 4.), (12., 21.)]);
        }
        Search => {
            circle(10., 10., 7.);
            poly(&[(15., 15.), (21., 21.)])
        }
        Close => {
            poly(&[(5., 5.), (19., 19.)]);
            poly(&[(5., 19.), (19., 5.)]);
        }
        Lock => {
            rect(5., 10., 14., 11.);
            poly(&[
                (8., 10.),
                (8., 6.),
                (10., 3.),
                (14., 3.),
                (16., 6.),
                (16., 10.),
            ]);
            poly(&[(12., 14.), (12., 17.)])
        }
        Picture => {
            rect(3., 3., 18., 18.);
            circle(9., 9., 1.5);
            poly(&[(4., 19.), (10., 13.), (13., 16.), (17., 12.), (21., 16.)])
        }
        Play => {
            rect(2., 5., 20., 14.);
            poly(&[(10., 9.), (15., 12.), (10., 15.), (10., 9.)])
        }
        Home => {
            poly(&[(2., 11.), (12., 3.), (22., 11.)]);
            poly(&[(5., 9.), (5., 21.), (19., 21.), (19., 9.)])
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Quiet,
    White,
    Primary,
    Disabled,
}

pub fn control(ui: &mut Ui, r: Rect, label: &str, mark: Mark, kind: Kind) -> Response {
    let id = ui.make_persistent_id((
        label,
        mark as u8,
        r.min.x.round() as i32,
        r.min.y.round() as i32,
    ));
    let mut res = ui.interact(
        r,
        id,
        if kind == Kind::Disabled {
            Sense::hover()
        } else {
            Sense::click()
        },
    );
    if kind != Kind::Disabled {
        res = res.on_hover_cursor(CursorIcon::PointingHand);
    }
    let hover = res.hovered() || res.has_focus();
    let p = ui.painter();
    let (bg, fg, border) = match kind {
        Kind::Primary => (if hover { DEEP } else { TEAL }, WHITE, Stroke::NONE),
        Kind::White => (
            if hover { CLOUD } else { WHITE },
            INK,
            Stroke::new(1.0f32, if hover { TEAL } else { RULE }),
        ),
        Kind::Disabled => (
            Color32::TRANSPARENT,
            Color32::from_rgb(163, 174, 182),
            Stroke::NONE,
        ),
        Kind::Quiet => (
            if hover { CLOUD } else { Color32::TRANSPARENT },
            if hover { TEAL } else { INK },
            Stroke::NONE,
        ),
    };
    p.rect(r, 8, bg, border, StrokeKind::Inside);
    let g = p.layout_no_wrap(label.into(), font(15., true), fg);
    let start = r.center().x - (g.size().x + if label.is_empty() { 20. } else { 27. }) * 0.5;
    glyph(p, mark, pos2(start + 10., r.center().y), 20., fg);
    p.galley(pos2(start + 27., r.center().y - g.size().y / 2.), g, fg);
    res
}

pub fn button(ui: &mut Ui, label: &str, primary: bool) -> Response {
    let background = if primary { TEAL } else { CLOUD };
    let b = Button::new(
        RichText::new(label)
            .font(font(15., true))
            .color(if primary { WHITE } else { INK }),
    )
    .fill(background)
    .stroke(if primary {
        Stroke::NONE
    } else {
        Stroke::new(1.0f32, RULE)
    })
    .corner_radius(7)
    .min_size(vec2(80., 36.));
    ui.add(b).on_hover_cursor(CursorIcon::PointingHand)
}

pub fn heading(ui: &mut Ui, s: &str) {
    ui.label(RichText::new(s).font(font(21., true)).color(INK));
}

pub fn note(ui: &mut Ui, s: &str) {
    ui.label(RichText::new(s).size(14.).color(MID));
}
