use anyhow::{Context, Result, bail};
use breadzip64::{
    Catalog, Destination, Encoding, Format, PackOptions, Progress, catalog, extract, pack, shell,
    test,
};
use std::{
    ffi::OsString,
    io::{self, BufWriter, Write},
    path::{Path, PathBuf},
    process::ExitCode,
};

const USAGE: &str = r#"빵집 64 · bz64
  bz64 list <파일>
  bz64 test <파일>
  bz64 extract <파일> [대상 폴더] [--smart | --here | --folder]
  bz64 pack <새 .zip | .7z | .tar | .tar.gz> <파일 또는 폴더> ...
  bz64 bread <대상 폴더>
  bz64 shell on | off | status
  --ask        암호를 화면에 표시하지 않고 입력
  --cp949      한국어 파일명 우선
  --standard   ZIP 기본 인코딩
  --           이후 인수는 경로로 처리
기존 파일을 덮어쓰지 않습니다. 풀기 기본값은 --smart입니다."#;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("오류 · {e:#}");
            ExitCode::FAILURE
        }
    }
}

#[derive(Default)]
struct Options {
    destination: Destination,
    encoding: Encoding,
    ask: bool,
    paths: Vec<PathBuf>,
}

impl Options {
    fn parse(mut args: impl Iterator<Item = OsString>) -> Result<Self> {
        let mut options = Self::default();
        while let Some(arg) = args.next() {
            match arg.to_str() {
                Some("--") => {
                    options.paths.extend(args.map(PathBuf::from));
                    break;
                }
                Some("--ask") => options.ask = true,
                Some("--smart") => options.destination = Destination::Smart,
                Some("--here") => options.destination = Destination::Here,
                Some("--folder") => options.destination = Destination::Folder,
                Some("--cp949") => options.encoding = Encoding::Korean,
                Some("--standard") => options.encoding = Encoding::Standard,
                Some(s) if s.starts_with("--") => bail!("알 수 없는 옵션 {s}"),
                _ => options.paths.push(arg.into()),
            }
        }
        Ok(options)
    }
}

fn run() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let command = args.next().unwrap_or_default();
    let command = command.to_str().context("명령을 확인해 주세요.")?;
    match command {
        "" | "help" | "-h" | "--help" => {
            println!("{USAGE}");
            return Ok(());
        }
        "--version" => {
            println!(
                "BreadZip64 {} · {} bit",
                env!("CARGO_PKG_VERSION"),
                usize::BITS
            );
            return Ok(());
        }
        _ => {}
    }

    let options = Options::parse(args)?;
    let (path, rest) = options.paths.split_first().context(USAGE)?;
    let progress = Progress::default();
    let password = if options.ask {
        rpassword::prompt_password("암호 입력  ")?
    } else {
        String::new()
    };
    let open = || catalog(path, options.encoding, &password, &progress);
    match command {
        "list" if rest.is_empty() => {
            let mut out = BufWriter::new(io::stdout().lock());
            list(&open()?, &mut out)?;
            out.flush()?;
        }
        "test" if rest.is_empty() => {
            let archive = open()?;
            test(&archive, &password, &progress)?;
            println!("검사 완료 · 파일 {}개", archive.files());
        }
        "extract" if rest.len() <= 1 => {
            let dest = rest
                .first()
                .map_or_else(|| breadzip64::parent_dir(path), PathBuf::as_path);
            let result = extract(
                &open()?,
                dest,
                options.destination,
                None,
                &password,
                &progress,
            )?;
            println!("풀기 완료 · 파일 {}개", result.files);
            for created in result.created {
                println!("{}", created.display());
            }
        }
        "pack" => {
            let format = Format::for_output(path)
                .context("출력 이름에 .zip, .7z, .tar 또는 .tar.gz 확장자를 붙이세요.")?;
            let opts = PackOptions {
                format,
                password,
                ..Default::default()
            };
            pack(path, rest, &opts, None, &progress)?;
            println!("압축 완료 · {}", path.display());
        }
        "bread" => println!("{}", shell::bread_folder(path)?.display()),
        "shell" => explorer_menu(path)?,
        _ => bail!(USAGE),
    }
    Ok(())
}

fn list(archive: &Catalog, out: &mut impl Write) -> io::Result<()> {
    writeln!(
        out,
        "{}\t{}개 파일\t{} bytes",
        archive.format.label(),
        archive.files(),
        archive.total
    )?;
    for entry in &archive.entries {
        let kind = if entry.dir {
            "DIR"
        } else if entry.locked {
            "LOCK"
        } else {
            "FILE"
        };
        writeln!(out, "{kind}\t{}\t{}", entry.size, entry.name)?;
    }
    Ok(())
}

fn explorer_menu(action: &Path) -> Result<()> {
    match action.to_str() {
        Some(mode @ ("on" | "off")) => {
            let exe = std::env::current_exe()?.with_file_name("BreadZip64.exe");
            shell::configure(&exe, mode == "on")?;
        }
        Some("status") => {}
        _ => bail!(USAGE),
    }
    println!(
        "탐색기 메뉴 · {}",
        if shell::installed() { "on" } else { "off" }
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Options> {
        Options::parse(args.iter().map(OsString::from))
    }

    #[test]
    fn options_stop_at_separator() {
        let opts = parse(&["--cp949", "--here", "--", "--standard", "--ask"]).unwrap();
        assert_eq!(opts.encoding, Encoding::Korean);
        assert_eq!(opts.destination, Destination::Here);
        assert!(!opts.ask);
        assert_eq!(opts.paths, ["--standard", "--ask"].map(PathBuf::from));
    }

    #[test]
    fn last_option_wins_and_unknown_options_fail() {
        let opts = parse(&[
            "경로",
            "--ask",
            "--here",
            "--folder",
            "--cp949",
            "--standard",
        ])
        .unwrap();
        assert_eq!(opts.encoding, Encoding::Standard);
        assert_eq!(opts.destination, Destination::Folder);
        assert!(opts.ask);
        assert!(parse(&["--missing"]).is_err());
    }
}
