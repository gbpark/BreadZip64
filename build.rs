use std::{
    env, fs,
    path::{Path, PathBuf},
};

fn rc_name(path: &Path) -> String {
    path.canonicalize()
        .expect("Missing build asset")
        .display()
        .to_string()
        .trim_start_matches(r"\\?\")
        .replace('\\', "/")
}

fn frame_48(ico: &[u8]) -> &[u8] {
    assert_eq!(&ico[..6], &[0, 0, 1, 0, 7, 0]);
    let entry = ico[6..]
        .as_chunks::<16>()
        .0
        .iter()
        .take(7)
        .find(|e| e[..2] == [48, 48])
        .expect("Missing 48px icon");
    let length = u32::from_le_bytes(entry[8..12].try_into().unwrap()) as usize;
    let offset = u32::from_le_bytes(entry[12..16].try_into().unwrap()) as usize;
    let png = &ico[offset..offset + length];
    assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
    png
}

fn main() {
    for file in [
        "assets/breadzip.rc",
        "assets/icons",
        "assets/breadzip.manifest",
    ] {
        println!("cargo:rerun-if-changed={file}");
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let mut rc = fs::read_to_string("assets/breadzip.rc").unwrap();
    let mut art = String::new();
    for (group, prefix, ids) in [
        ("APP", "app", 1..=1),
        ("FOLDERS", "folder-", 130..=170),
        ("FORMATS", "format-", 201..=239),
    ] {
        art.push_str(&format!("const {group}: &[&[u8]] = &[\n"));
        for id in ids {
            let name = if id == 1 {
                prefix.to_string()
            } else {
                format!("{prefix}{id}")
            };
            let file = Path::new("assets/icons").join(format!("{name}.ico"));
            rc.push_str(&format!("\n{id} ICON \"{}\"\n", rc_name(&file)));
            let ico = fs::read(file).unwrap();
            fs::write(out.join(format!("{name}.png")), frame_48(&ico)).unwrap();
            art.push_str(&format!("include_bytes!(\"{name}.png\"),\n"));
        }
        art.push_str("];\n");
    }
    for (group, suffix) in [("NORMAL", ""), ("HOT", "-hot")] {
        art.push_str(&format!("const {group}: &[&[u8]] = &[\n"));
        for i in 0..9 {
            let name = format!("tool-{i}{suffix}.png");
            fs::copy(Path::new("assets/icons").join(&name), out.join(&name)).unwrap();
            art.push_str(&format!("include_bytes!(\"{name}\"),\n"));
        }
        art.push_str("];\n");
    }
    fs::write(out.join("ui_art.rs"), art).unwrap();

    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        rc = rc.replace(
            "assets/breadzip.manifest",
            &rc_name(Path::new("assets/breadzip.manifest")),
        );
        let rc_path = out.join("breadzip.rc");
        fs::write(&rc_path, rc).unwrap();
        embed_resource::compile(rc_path, embed_resource::NONE)
            .manifest_required()
            .unwrap();
    }
}
