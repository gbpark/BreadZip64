use egui::{ColorImage, Context, TextureHandle, TextureId, TextureOptions};

include!(concat!(env!("OUT_DIR"), "/ui_art.rs"));
pub const MAIN: &[u8] = APP[0];

pub struct Art {
    main: TextureHandle,
    formats: Vec<TextureHandle>,
    folders: Vec<TextureHandle>,
    normal: Vec<TextureHandle>,
    hot: Vec<TextureHandle>,
}

impl Art {
    pub fn new(ctx: &Context) -> Self {
        let load = |key: &str, data: &[u8]| {
            let im = image::load_from_memory_with_format(data, image::ImageFormat::Png)
                .expect("Invalid embedded icon")
                .to_rgba8();
            let size = [im.width() as usize, im.height() as usize];
            let pixels = ColorImage::from_rgba_unmultiplied(size, &im);
            ctx.load_texture(key, pixels, TextureOptions::LINEAR)
        };
        let group = |key: &str, data: &[&[u8]]| {
            data.iter()
                .enumerate()
                .map(|(i, item)| load(&format!("{key}-{i}"), item))
                .collect()
        };
        Self {
            main: load("app", MAIN),
            formats: group("format", FORMATS),
            folders: group("folder", FOLDERS),
            normal: group("tool", NORMAL),
            hot: group("tool-hot", HOT),
        }
    }

    pub fn main(&self) -> TextureId {
        self.main.id()
    }

    pub fn by_ext(&self, ext: &str) -> Option<TextureId> {
        let num = breadzip64::shell::archive_icon_number(ext)?;
        Some(self.formats[usize::from(num) - 1].id())
    }

    pub fn archive(&self, name: &str, ext: &str) -> Option<TextureId> {
        if ext.eq_ignore_ascii_case("001") && name.to_ascii_lowercase().ends_with(".7z.001") {
            return self.by_ext("7z.001");
        }
        self.by_ext(ext)
    }

    pub fn folder_at(&self, index: usize) -> TextureId {
        self.folders[index].id()
    }

    pub fn folder(&self, name: &str) -> TextureId {
        let leaf = name.rsplit('/').next().unwrap_or(name);
        let base = leaf
            .rsplit_once(" (")
            .filter(|(_, s)| {
                s.strip_suffix(')')
                    .is_some_and(|n| n.parse::<usize>().is_ok())
            })
            .map_or(leaf, |(base, _)| base);
        let i = breadzip64::shell::FOLDERS
            .iter()
            .position(|&s| s == base)
            .unwrap_or(6);
        self.folder_at(i)
    }

    pub fn toolbar(&self, idx: usize, hover: bool) -> TextureId {
        if hover {
            self.hot[idx].id()
        } else {
            self.normal[idx].id()
        }
    }
}
