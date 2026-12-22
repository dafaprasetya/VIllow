# Build VIllow

**Bahasa Indonesia** · [English](#english)

Panduan lengkap ada di [README.md](README.md#cara-build). Ringkasnya, di Windows 10/11 x64 dengan Rust (rustup),
Visual Studio 2022 Build Tools (C++ dan Windows SDK) dan paket rilis Larp-Navi v16.7 yang sudah diekstrak:

```
build.bat "D:\Larp-Navi-v16.7-RDNA1"     :: larp.exe + file runtime di target\villow\release
launcher\build-launcher.bat               :: launcher VIllow.exe (opsional; lihat launcher\README.md)
package.bat 1.0                           :: paket rilis dist\VIllow-1.0\ + dist\VIllow-1.0.zip + SHA256SUMS.txt
cargo test --locked --workspace --no-fail-fast -- --test-threads=2
```

Paket rilis berisi `VIllow.exe`, `bin\` (larp.exe, dxil.dll, msvcp140.dll, D3D12\, fsr\, xess\, shader-replace\),
README.md, LICENSE, CREDITS.md, CHANGELOG-VILLOW.md, `licenses\` dan THIRD-PARTY-NOTICES.txt. Jangan memasukkan cache,
save, log, `villow.ini` atau simbol debug (`.pdb`).

---

## English

The full guide is in [README.md](README.md#how-to-build). In short, on Windows 10/11 x64 with Rust (rustup), Visual
Studio 2022 Build Tools (C++ and a Windows SDK) and the Larp-Navi v16.7 release package extracted:

```
build.bat "D:\Larp-Navi-v16.7-RDNA1"     :: larp.exe + runtime files in target\villow\release
launcher\build-launcher.bat               :: the VIllow.exe launcher (optional; see launcher\README.md)
package.bat 1.0                           :: release package dist\VIllow-1.0\ + dist\VIllow-1.0.zip + SHA256SUMS.txt
cargo test --locked --workspace --no-fail-fast -- --test-threads=2
```

The release package holds `VIllow.exe`, `bin\` (larp.exe, dxil.dll, msvcp140.dll, D3D12\, fsr\, xess\, shader-replace\),
README.md, LICENSE, CREDITS.md, CHANGELOG-VILLOW.md, `licenses\` and THIRD-PARTY-NOTICES.txt. Do not include caches,
saves, logs, `villow.ini` or debug symbols (`.pdb`).
