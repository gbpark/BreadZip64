use breadzip64::*;
use std::{
    collections::BTreeSet,
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use tempfile::tempdir;
use zip::write::SimpleFileOptions;
fn p() -> Progress {
    Progress::default()
}

fn get(path: &Path) -> Catalog {
    catalog(path, Encoding::Auto, "", &p()).unwrap()
}

fn put_zip(path: &Path, files: &[(&str, &str)]) {
    let mut w = zip::ZipWriter::new(fs::File::create(path).unwrap());
    for (n, s) in files {
        w.start_file(
            n,
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored),
        )
        .unwrap();
        w.write_all(s.as_bytes()).unwrap();
    }
    w.finish().unwrap();
}

fn setup(parent: &Path) -> PathBuf {
    let dir = parent.join("빵 폴더");
    fs::create_dir_all(dir.join("빈 폴더")).unwrap();
    fs::write(dir.join("안녕.txt"), "반갑습니다!").unwrap();
    fs::write(dir.join("zero.dat"), []).unwrap();
    fs::write(
        dir.join("data.bin"),
        (0..=255u8).cycle().take(321000).collect::<Vec<_>>(),
    )
    .unwrap();
    dir
}

fn roundtrip(format: Format, level: u8, pw: &str) {
    let d = tempdir().unwrap();
    let source = setup(d.path());
    let archive = d.path().join(format!("sample.{}", format.label()));
    let opts = PackOptions {
        format,
        level,
        password: pw.to_owned(),
    };
    pack(&archive, std::slice::from_ref(&source), &opts, None, &p()).unwrap();
    let c = catalog(&archive, Encoding::Auto, pw, &p()).unwrap();
    assert_eq!(c.format, format);
    assert_eq!(c.files(), 3);
    assert!(c.single_folder());
    test(&c, pw, &p()).unwrap();
    if !pw.is_empty() {
        assert!(c.locked());
        assert!(test(&c, "wrong", &p()).is_err());
    }
    let i = c
        .entries
        .iter()
        .position(|e| e.name.ends_with(".txt"))
        .unwrap();
    assert_eq!(preview(&c, i, pw, &p()).unwrap(), "반갑습니다!".as_bytes());
    let out = d.path().join("풀기");
    let r = extract(&c, &out, Destination::Smart, None, pw, &p()).unwrap();
    assert_eq!(r.folder, out.join("빵 폴더"));
    assert!(r.folder.join("빈 폴더").is_dir());
    for path in ["안녕.txt", "zero.dat", "data.bin"] {
        assert_eq!(
            fs::read(source.join(path)).unwrap(),
            fs::read(r.folder.join(path)).unwrap()
        );
    }
    fs::write(r.folder.join("안녕.txt"), "original").unwrap();
    let r2 = extract(&c, &out, Destination::Smart, None, pw, &p()).unwrap();
    assert_eq!(r2.folder, out.join("빵 폴더 (2)"));
    assert!(r2.renamed);
    assert_eq!(
        fs::read_to_string(r.folder.join("안녕.txt")).unwrap(),
        "original"
    );
}

#[test]
fn zip() {
    roundtrip(Format::Zip, 6, "")
}

#[test]
fn zip_store() {
    roundtrip(Format::Zip, 0, "")
}

#[test]
fn zip_encrypted() {
    roundtrip(Format::Zip, 9, "비밀번호7!")
}

#[test]
fn seven() {
    roundtrip(Format::Seven, 1, "")
}

#[test]
fn seven_encrypted() {
    roundtrip(Format::Seven, 1, "abc123")
}

#[test]
fn tar() {
    roundtrip(Format::Tar, 0, "")
}

#[test]
fn tgz() {
    roundtrip(Format::TarGz, 6, "")
}

#[test]
fn smart_and_here() {
    let d = tempdir().unwrap();
    let zip = d.path().join("사본.zip");
    put_zip(&zip, &[("file.txt", "abc"), ("d/data", "ok")]);
    let c = get(&zip);
    assert!(!c.single_folder());
    let folder = d.path().join("out");
    let r = extract(&c, &folder, Destination::Smart, None, "", &p()).unwrap();
    assert_eq!(r.folder, folder.join("사본"));
    assert!(r.folder.join("file.txt").exists());
    fs::write(folder.join("file.txt"), "old").unwrap();
    let r = extract(
        &c,
        &folder,
        Destination::Here,
        Some(&BTreeSet::from([0])),
        "",
        &p(),
    )
    .unwrap();
    assert!(r.renamed);
    assert_eq!(fs::read_to_string(folder.join("file.txt")).unwrap(), "old");
    assert_eq!(
        fs::read_to_string(folder.join("file (2).txt")).unwrap(),
        "abc"
    );
    assert!(!folder.join("d").exists());
    let r = extract(
        &c,
        &folder,
        Destination::Folder,
        Some(&BTreeSet::from([1])),
        "",
        &p(),
    )
    .unwrap();
    assert!(r.folder.join("d/data").exists());
    assert!(!r.folder.join("file.txt").exists());
}

#[test]
fn rejects_unsafe_names() {
    let d = tempdir().unwrap();
    for name in [
        "../escaped.txt",
        "..\\file",
        "/abs",
        "C:/foo",
        "\\\\host\\x",
        "PRN.txt",
        "foo/COM1.dat",
        "name:stream",
        "end.",
        "end ",
        "A/../b",
        "foo?",
        "<mal>",
        "NUL",
    ] {
        let zip = d.path().join("bad.zip");
        put_zip(&zip, &[(name, "oops")]);
        assert!(catalog(&zip, Encoding::Auto, "", &p()).is_err(), "{name}");
    }
}

#[test]
fn rejects_shadowing() {
    let d = tempdir().unwrap();
    let zip = d.path().join("bad.zip");
    for n in ["A", "A/child"] {
        put_zip(&zip, &[("a", "1"), (n, "2")]);
        assert!(catalog(&zip, Encoding::Auto, "", &p()).is_err())
    }
}

#[test]
fn cancellation_preserves_input() {
    let d = tempdir().unwrap();
    let src = setup(d.path());
    let zip = d.path().join("ok.zip");
    let prog = p();
    prog.cancel();
    assert!(pack(&zip, &[src], &PackOptions::default(), None, &prog).is_err());
    assert!(!zip.exists());
    put_zip(&zip, &[("test.txt", "ok")]);
    let c = get(&zip);
    assert!(extract(&c, d.path(), Destination::Here, None, "", &prog).is_err());
    assert_eq!(fs::read_dir(d.path()).unwrap().count(), 2);
}

#[test]
fn rejects_changed_archive() {
    let d = tempdir().unwrap();
    let zip = d.path().join("src.zip");
    put_zip(&zip, &[("test.txt", "ok")]);
    let c = get(&zip);
    put_zip(&zip, &[("test.txt", "changed")]);
    assert!(extract(&c, d.path(), Destination::Here, None, "", &p()).is_err());
    assert!(!d.path().join("test.txt").exists());
}

#[test]
fn damaged_zip_rolls_back() {
    let d = tempdir().unwrap();
    let zip = d.path().join("damaged.zip");
    put_zip(&zip, &[("good", "safe data"), ("bad", "corrupt this text")]);
    let mut data = fs::read(&zip).unwrap();
    let pos = data.windows(7).position(|s| s == b"corrupt").unwrap();
    data[pos] ^= 1;
    fs::write(&zip, &data).unwrap();
    let c = get(&zip);
    assert!(test(&c, "", &p()).is_err());
    assert!(extract(&c, d.path(), Destination::Here, None, "", &p()).is_err());
    assert_eq!(fs::read_dir(d.path()).unwrap().count(), 1);
}

#[test]
fn zip_cp949_filename() {
    let d = tempdir().unwrap();
    let zip = d.path().join("cp949.zip");
    put_zip(&zip, &[("abcd.txt", "hi")]);
    let mut data = fs::read(&zip).unwrap();
    let (name, _, _) = encoding_rs::EUC_KR.encode("한글");
    for i in 0..data.len() - 4 {
        if &data[i..i + 4] == b"abcd" {
            data[i..i + 4].copy_from_slice(&name);
        }
    }
    fs::write(&zip, data).unwrap();
    let c = get(&zip);
    assert_eq!(c.entries[0].name, "한글.txt");
    assert_eq!(preview(&c, 0, "", &p()).unwrap(), b"hi");
}

#[test]
fn edit_zip_to_copy() {
    let d = tempdir().unwrap();
    let zip = d.path().join("단팥.zip");
    let dest = d.path().join("새.zip");
    put_zip(&zip, &[("a", "hi"), ("b", "bye")]);
    let c = get(&zip);
    let input = d.path().join("c");
    fs::write(&input, "new").unwrap();
    pack(
        &dest,
        &[input],
        &PackOptions::default(),
        Some(ZipEdit {
            base: &c,
            remove: &BTreeSet::from([1]),
        }),
        &p(),
    )
    .unwrap();
    let saved = get(&dest);
    test(&saved, "", &p()).unwrap();
    assert_eq!(saved.entries[0].name, "a");
    assert_eq!(saved.entries[1].name, "c");
    assert_eq!(get(&zip), c);
    assert!(pack(&zip, &[dest], &PackOptions::default(), None, &p()).is_err());
    assert_eq!(get(&zip), c);
}

#[test]
fn bread_folders_dont_collide() {
    let d = tempdir().unwrap();
    let a = shell::bread_folder(d.path()).unwrap();
    let b = shell::bread_folder(d.path()).unwrap();
    assert!(a.is_dir() && b.is_dir());
    assert_ne!(a, b);
}

#[test]
fn raw_alz() {
    let d = tempdir().unwrap();
    let path = d.path().join("sample.alz");
    let mut bytes = b"ALZ\x01\0\0\0\0BLZ\x01\x05\x00\x00\x00\x00\x00\x00\x10\x00\x00\x00".to_vec();
    bytes.extend(crc32fast::hash(b"hello").to_le_bytes());
    bytes.extend(b"\x05\x05a.txthelloCLZ\x01\0\0\0\0\0\0\0\0CLZ\x02");
    fs::write(&path, bytes).unwrap();
    let c = get(&path);
    assert_eq!(c.format, Format::Alz);
    assert_eq!(preview(&c, 0, "", &p()).unwrap(), b"hello");
}

#[test]
fn gzip_stream() {
    let d = tempdir().unwrap();
    let path = d.path().join("sample.txt.gz");
    let mut gz = flate2::write::GzEncoder::new(
        fs::File::create(&path).unwrap(),
        flate2::Compression::default(),
    );
    gz.write_all(b"hello").unwrap();
    gz.finish().unwrap();
    let c = get(&path);
    assert_eq!(c.format, Format::Gz);
    assert_eq!(c.entries[0].name, "sample.txt");
    let r = extract(&c, d.path(), Destination::Here, None, "", &p()).unwrap();
    assert_eq!(fs::read(&r.created[0]).unwrap(), b"hello");
}

#[cfg(unix)]
#[test]
fn link_input_is_rejected() {
    let d = tempdir().unwrap();
    let root = setup(d.path());
    std::os::unix::fs::symlink(d.path(), root.join("loop")).unwrap();
    assert!(
        pack(
            &d.path().join("out.zip"),
            &[root],
            &PackOptions::default(),
            None,
            &p()
        )
        .is_err()
    );
}

#[test]
fn split_archives_across_many_boundaries() {
    let temp = tempdir().unwrap();
    let src = setup(temp.path());
    for (ext, format) in [("zip", Format::Zip), ("7z", Format::Seven)] {
        let arc = temp.path().join(format!("test.{ext}"));
        pack(
            &arc,
            std::slice::from_ref(&src),
            &PackOptions {
                format,
                level: 1,
                password: String::new(),
            },
            None,
            &p(),
        )
        .unwrap();
        let data = fs::read(&arc).unwrap();
        let part = |n| temp.path().join(format!("test.{ext}.{n:03}"));
        for (i, chunk) in data.chunks(180).enumerate() {
            fs::write(part(i + 1), chunk).unwrap();
        }
        let c = get(&part(1));
        assert_eq!(c.files(), 3);
        assert_eq!(c.packed, data.len() as u64);
        assert_eq!(archive_stem(&c.path), "test");
        test(&c, "", &p()).unwrap();
        fs::remove_file(part(2)).unwrap();
        assert!(test(&c, "", &p()).is_err());
    }
}

#[test]
fn root_marker_does_not_shift_zip_contents() {
    let temp = tempdir().unwrap();
    let src = temp.path().join("sample.zip");
    let mut w = zip::ZipWriter::new(fs::File::create(&src).unwrap());
    w.add_directory("./", SimpleFileOptions::default()).unwrap();
    w.start_file("./한글.txt", SimpleFileOptions::default())
        .unwrap();
    w.write_all("복원".as_bytes()).unwrap();
    w.finish().unwrap();
    let c = get(&src);
    assert_eq!(c.entries.len(), 1);
    assert_eq!(preview(&c, 0, "", &p()).unwrap(), "복원".as_bytes());
    let out = temp.path().join("copy.zip");
    pack(
        &out,
        &[],
        &Default::default(),
        Some(ZipEdit {
            base: &c,
            remove: &BTreeSet::new(),
        }),
        &p(),
    )
    .unwrap();
    assert_eq!(preview(&get(&out), 0, "", &p()).unwrap(), "복원".as_bytes());
}

#[test]
fn selected_folder_icon_keeps_its_name() {
    let temp = tempdir().unwrap();
    let name = shell::FOLDERS[1];
    let one = shell::bread_folder_with(temp.path(), Some(1)).unwrap();
    let two = shell::bread_folder_with(temp.path(), Some(1)).unwrap();
    assert_eq!(one, temp.path().join(name));
    assert_eq!(two, temp.path().join(format!("{name} (2)")));
    #[cfg(windows)]
    {
        let ini = fs::read(one.join("desktop.ini")).unwrap();
        let s = String::from_utf16(
            &ini.as_chunks::<2>()
                .0
                .iter()
                .map(|v| u16::from_le_bytes([v[0], v[1]]))
                .collect::<Vec<_>>(),
        )
        .unwrap();
        assert!(s.starts_with('\u{feff}'));
        assert!(s.contains(",-131\r\n"));
        assert!(s.contains("IconIndex=-131\r\n"));
    }
    assert!(shell::bread_folder_with(temp.path(), Some(usize::MAX)).is_err());
    assert_eq!(shell::archive_icon_number("ZIP"), Some(33));
    assert_eq!(shell::archive_icon_number("eGg"), Some(39));
    assert_eq!(shell::archive_icon_number("exe"), None);
}

#[test]
fn alz_korean_compressed_methods() {
    use std::io::Read;
    let temp = tempdir().unwrap();
    let dest = temp.path().join("packed.alz");
    let mut archive = b"ALZ\x01\0\0\0\0".to_vec();
    let text = "압축 해제 시험\n".repeat(4000);
    let plain = text.as_bytes();
    for method in [1u8, 2] {
        let mut compressed = Vec::new();
        if method == 1 {
            bzip2::read::BzEncoder::new(plain, bzip2::Compression::default())
                .read_to_end(&mut compressed)
                .unwrap();
        } else {
            flate2::read::DeflateEncoder::new(plain, flate2::Compression::default())
                .read_to_end(&mut compressed)
                .unwrap();
        }
        let (name, _, _) = encoding_rs::EUC_KR.encode(if method == 1 {
            "옛날.txt"
        } else {
            "자료.txt"
        });
        archive.extend(b"BLZ\x01");
        archive.extend((name.len() as u16).to_le_bytes());
        archive.extend([0, 0, 0, 0, 0, 0x40, 0, method, 0]);
        archive.extend(crc32fast::hash(plain).to_le_bytes());
        archive.extend((compressed.len() as u32).to_le_bytes());
        archive.extend((plain.len() as u32).to_le_bytes());
        archive.extend(name.as_ref());
        archive.extend(compressed);
    }
    archive.extend(b"CLZ\x01\0\0\0\0\0\0\0\0CLZ\x02");
    fs::write(&dest, &archive).unwrap();
    let c = get(&dest);
    assert_eq!(c.entries[1].name, "자료.txt");
    for i in 0..2 {
        assert_eq!(preview(&c, i, "", &p()).unwrap(), plain);
    }
    archive[21] ^= 1;
    fs::write(&dest, &archive).unwrap();
    assert!(test(&get(&dest), "", &p()).is_err());
}

#[test]
fn alz_real_fixtures() {
    let root = Path::new("tests/data/alz");
    for name in [
        "enc_deflate.alz",
        "enc_store.alz",
        "zip20.alz",
        "bzip2.alz",
        "bzip2_dlz.alz",
        "split_store.alz",
    ] {
        let c = get(&root.join(name));
        let encrypted = name.starts_with("enc_") || name == "zip20.alz";
        assert_eq!(c.locked(), encrypted);
        if encrypted {
            assert!(test(&c, "", &p()).is_err());
        }
        let pw = if encrypted { "test1234" } else { "" };
        test(&c, pw, &p()).unwrap();
        let out = tempdir().unwrap();
        let x = extract(&c, out.path(), Destination::Here, None, pw, &p()).unwrap();
        assert_eq!(x.files, c.files());
        for e in &c.entries {
            if !e.dir {
                let file = fs::read(out.path().join(&e.name)).unwrap();
                assert_eq!(file.len() as u64, e.size);
                assert_eq!(crc32fast::hash(&file), e.crc.unwrap());
            }
        }
    }
}

#[test]
fn missing_alz_volume_rejected() {
    let d = tempdir().unwrap();
    let dest = d.path().join("parts.alz");
    fs::copy("tests/data/alz/split_store.alz", &dest).unwrap();
    assert!(catalog(&dest, Encoding::Auto, "", &p()).is_err());
    fs::copy("tests/data/alz/split_store.a01", dest.with_extension("a00")).unwrap();
    assert!(catalog(&dest, Encoding::Auto, "", &p()).is_err());
}

#[test]
fn truncated_tar_is_rejected_even_when_skipping_file_data() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("truncated.tar");
    let mut header = tar::Header::new_gnu();
    header.set_path("large.bin").unwrap();
    header.set_size((129 << 30) + 257);
    header.set_cksum();
    fs::write(&path, header.as_bytes()).unwrap();
    let err = catalog(&path, Encoding::Auto, "", &p()).unwrap_err();
    assert!(format!("{err:#}").contains("데이터가 잘렸습니다"));
}

#[test]
fn selective_tar_extraction_skips_unwanted_entries() {
    let dir = tempdir().unwrap();
    let first = dir.path().join("first.dat");
    let last = dir.path().join("마지막.txt");
    fs::write(&first, vec![5; 262_147]).unwrap();
    fs::write(&last, b"selected").unwrap();
    for format in [Format::Tar, Format::TarGz] {
        let path = dir.path().join(format!("input.{}", format.label()));
        let dest = dir.path().join(format.label());
        let options = PackOptions {
            format,
            ..Default::default()
        };
        pack(&path, &[first.clone(), last.clone()], &options, None, &p()).unwrap();
        let c = get(&path);
        assert_eq!(c.total, 262_155);
        assert_eq!(preview(&c, 1, "", &p()).unwrap(), b"selected");
        let progress = p();
        let result = extract(
            &c,
            &dest,
            Destination::Here,
            Some(&BTreeSet::from([1])),
            "",
            &progress,
        )
        .unwrap();
        assert_eq!(result.files, 1);
        assert!(!dest.join("first.dat").exists());
        assert_eq!(fs::read(dest.join("마지막.txt")).unwrap(), b"selected");
        let (done, total, _) = progress.snapshot();
        assert_eq!((done, total), (8, 8));
    }
}

#[test]
fn deep_paths_can_be_packed_and_restored() {
    let base = tempdir().unwrap();
    let nested = "d/".repeat(160);
    let name = format!("{nested}한글.txt");
    let data = "깊은 폴더도 복원";
    let zip = base.path().join("원본.zip");
    put_zip(&zip, &[(&name, data)]);
    let cat = get(&zip);
    test(&cat, "", &p()).unwrap();
    assert_eq!(preview(&cat, 0, "", &p()).unwrap(), data.as_bytes());
    let target = base.path().join("out");
    let restored = extract(&cat, &target, Destination::Here, None, "", &p()).unwrap();
    assert_eq!(restored.files, 1);
    assert_eq!(fs::read(target.join(&name)).unwrap(), data.as_bytes());
    let second = base.path().join("repacked.zip");
    pack(
        &second,
        &[target.join("d")],
        &PackOptions::default(),
        None,
        &p(),
    )
    .unwrap();
    let packed = get(&second);
    assert_eq!(packed.entries.len(), 161);
    assert_eq!(packed.entries.last().unwrap().name, name);
    test(&packed, "", &p()).unwrap();
}

#[test]
fn output_format_uses_the_full_suffix() {
    for format in Format::WRITABLE {
        let name = format!("한글 자료.{}", format.label().to_lowercase());
        assert!(format.matches_name(&name));
        assert_eq!(Format::for_output(Path::new(&name)), Some(format));
    }
    assert_eq!(
        Format::for_output(Path::new("자료.TaR.gZ")),
        Some(Format::TarGz)
    );
    assert_eq!(
        Format::for_output(Path::new("자료.TGZ")),
        Some(Format::TarGz)
    );
    for name in [
        "한글",
        "한글.gZ",
        "파일.zip.tmp",
        "폴더.zip/자료",
        "파일.RAR",
        "zip",
    ] {
        assert_eq!(Format::for_output(Path::new(name)), None);
    }
}

#[test]
fn selection_summary_matches_smart_extraction() {
    let dir = tempdir().unwrap();
    let archive = dir.path().join("자료.zip");
    put_zip(
        &archive,
        &[("사진/a", "abc"), ("사진/b", "xyz"), ("c", "extra")],
    );
    let catalog = get(&archive);
    let selected = BTreeSet::from([0, 1]);
    let info = catalog.selection_info(Some(&selected)).unwrap();
    assert_eq!(
        info,
        SelectionInfo {
            total: 6,
            files: 2,
            locked: false,
            single_folder: true
        }
    );
    assert!(!catalog.single_folder());
    let dest = dir.path().join("out");
    let result = extract(
        &catalog,
        &dest,
        Destination::Smart,
        Some(&selected),
        "",
        &p(),
    )
    .unwrap();
    assert_eq!(result.files, info.files);
    assert_eq!(result.folder, dest.join("사진"));
    assert!(!dest.join("c").exists());
}

#[test]
fn invalid_selection_leaves_no_output() {
    let dir = tempdir().unwrap();
    let archive = dir.path().join("입력.zip");
    put_zip(&archive, &[("a", "a")]);
    let catalog = get(&archive);
    let dest = dir.path().join("out");
    for subset in [
        BTreeSet::new(),
        BTreeSet::from([0, 1]),
        BTreeSet::from([usize::MAX]),
    ] {
        assert!(catalog.selection_info(Some(&subset)).is_err());
        assert!(extract(&catalog, &dest, Destination::Here, Some(&subset), "", &p()).is_err());
        assert!(!dest.exists());
    }
}
