use crate::file_name;
use breadzip64::{self as bz, Catalog, Destination, Format};
use std::{
    collections::{BTreeSet, HashSet},
    path::{Path, PathBuf},
    sync::Arc,
};

type Indices = Arc<BTreeSet<usize>>;

pub struct ExtractPlan {
    pub path: String,
    pub mode: Destination,
    pub selected: Option<Indices>,
    pub info: bz::SelectionInfo,
}

impl ExtractPlan {
    pub fn new(
        catalog: &Catalog,
        mode: Destination,
        selected: Option<Indices>,
    ) -> anyhow::Result<Self> {
        Ok(Self {
            path: bz::parent_dir(&catalog.path).display().to_string(),
            mode,
            info: catalog.selection_info(selected.as_deref())?,
            selected,
        })
    }

    pub fn select(&mut self, catalog: &Catalog, selected: Option<Indices>) -> anyhow::Result<()> {
        self.info = catalog.selection_info(selected.as_deref())?;
        self.selected = selected;
        Ok(())
    }
}

#[derive(Default)]
pub struct PackForm {
    pub inputs: Vec<PathBuf>,
    pub dest: String,
    pub options: bz::PackOptions,
    pub excluded: Option<Indices>,
}

impl PackForm {
    pub fn new(inputs: Vec<PathBuf>) -> Self {
        let mut form = Self::default();
        form.add(inputs);
        form
    }

    pub fn edit(catalog: &Catalog, excluded: Indices) -> Self {
        Self {
            dest: next_path(
                &catalog.path,
                &format!("{} 사본", bz::archive_stem(&catalog.path)),
                Format::Zip,
            ),
            excluded: Some(excluded),
            ..Self::default()
        }
    }

    pub fn add(&mut self, paths: Vec<PathBuf>) {
        if self.dest.is_empty()
            && let Some(first) = paths.first()
        {
            let name = if first.is_dir() {
                file_name(first)
            } else {
                bz::archive_stem(first)
            };
            self.dest = next_path(first, &name, self.options.format);
        }
        let mut seen: HashSet<_> = self.inputs.iter().map(PathBuf::as_path).collect();
        let unique: Vec<_> = paths.iter().map(|p| seen.insert(p.as_path())).collect();
        self.inputs.extend(
            paths
                .into_iter()
                .zip(unique)
                .filter_map(|(p, is_new)| is_new.then_some(p)),
        );
    }

    pub fn change_format(&mut self, new: Format) {
        if !self.dest.is_empty() {
            let existing = Path::new(&self.dest);
            self.dest = next_path(existing, &bz::archive_stem(existing), new);
        }
        if !new.can_encrypt() {
            self.options.password.clear()
        }
        if new == Format::Seven && self.options.level == 0 {
            self.options.level = 1;
        }
        self.options.format = new;
    }
}

fn next_path(original: &Path, stem: &str, format: Format) -> String {
    let ext = format.label().to_ascii_lowercase();
    let stem = if stem.is_empty() {
        "새 압축 파일"
    } else {
        stem
    };
    for i in 1..=1000 {
        let name = if i == 1 {
            format!("{stem}.{ext}")
        } else {
            format!("{stem} ({i}).{ext}")
        };
        let file = bz::parent_dir(original).join(name);
        if !file.exists() {
            return file.display().to_string();
        }
    }
    String::new()
}
