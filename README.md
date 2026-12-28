# 빵집 64

Windows x64용 Rust 기반 압축 프로그램입니다.

## 빌드 및 테스트

Rust 1.99 이상, Visual Studio C++ Build Tools, Windows SDK가 필요합니다.

```powershell
$target = 'x86_64-pc-windows-msvc'
rustup target add $target
cargo build --locked --release --target $target
cargo test --locked --release --target $target --all-targets
```

`target\x86_64-pc-windows-msvc\release`에 `BreadZip64.exe`(GUI)와 `bz64.exe`(CLI)가 생성됩니다.

[글꼴](assets/OFL.txt) · [RAR](docs/unrar-rs-LICENSE.txt) · [ALZ·EGG](vendor/README.md)
