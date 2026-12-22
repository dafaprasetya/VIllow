# VIllow

[![License: GPL-3.0-or-later](https://img.shields.io/badge/license-GPL--3.0--or--later-blue.svg)](LICENSE)
[![Base: Larp-Navi rdna1/v16.9](https://img.shields.io/badge/base-Larp--Navi%20rdna1%2Fv16.9-informational)](https://github.com/kazin1898/Larp-Navi)
[![Target: low and mid-range PCs](https://img.shields.io/badge/target-PC%20kentang%20%2F%20mid--range-red)](#bahasa-indonesia)

**Bahasa Indonesia** · [English](#english)

> **Disclaimer:** repositori ini **tidak berisi file, kode, atau aset game apa pun**. Anda butuh salinan game Anda
> sendiri. Proyek ini tidak berafiliasi dengan, atau didukung oleh, pengembang maupun penerbit game.
>
> **Disclaimer:** this repository contains **no game files, code, or assets**. You need your own copy of the game.
> This project is not affiliated with or endorsed by the game's developer or publisher.

---

## Bahasa Indonesia

### Apa itu VIllow?
VIllow adalah fork komunitas dari [Larp-Navi](https://github.com/kazin1898/Larp-Navi) (yang dibangun di atas
[LarpCity](https://github.com/larpcity/larp) + [larp-nomesh-patch](https://github.com/cgz12345/larp-nomesh-patch))
dengan satu tujuan: **membuat GTA VI (salinan Xbox Series milik Anda) playable di PC kentang dan mid-range**:
- FPS asli game yang **stabil**, lalu frame generation 2x supaya terasa lancar di layar;
- **kualitas tidak dikorbankan**: NPC, lalu lintas, jarak pandang, bayangan dan pencahayaan tetap seperti aslinya;
- setiap perubahan **diukur dulu** (A/B dari `play.log`) dan hanya dipertahankan kalau terbukti membantu.

PC acuan: **Ryzen 5 2600** (6 core / 12 thread), **RX 5700 XT 8 GB** (RDNA 1: tanpa mesh shader, tanpa ray tracing),
RAM 16 GB DDR4-2667, layar 1366x768. Di PC seperti ini game dibatasi oleh **CPU**.

### Hasil terukur (20-12-2026, rute kota yang sama, frame generation 2x)
FPS asli game (frame hasil frame generation tidak dihitung), dikelompokkan menurut jumlah objek yang digambar per
frame, hanya setelah semua pipeline selesai dikompilasi:

| Objek per frame | VIllow lama (LumeGX 1.0.9) | Larp-Navi v16.7 | **VIllow (sekarang)** |
|---|---|---|---|
| 1.500–3.500 (ringan) | 19,0 fps | 20,0 fps | **18,4–19,7 fps** |
| 3.500–4.500 | 14,7 fps | 16,9 fps | **15,6–17,1 fps** |
| 4.500–5.500 | 13,5 fps | 16,1 fps | **15,7–15,8 fps** |
| 5.500+ (kota padat, hujan, polisi) | 12,4 fps | 15,8 fps | **14,6–14,7 fps** |

Dengan frame generation 2x, yang tampil di layar sekitar 30–40 fps. Untuk 25 fps **asli** di kota padat dibutuhkan CPU
yang lebih cepat (mis. Ryzen 5 5600 / 5700X3D di board AM4 yang sama).

### Yang ditambahkan dan diperbaiki VIllow
**Di atas Larp-Navi `rdna1/v16.9` (branch `main` / `villow`):**
| Perubahan | Jenis | Asal / referensi |
|---|---|---|
| Reverb audio (konvolusi) melewati kerja pada bagian hening; nilai output identik (ada test) | Optimasi CPU | Ide dari [VODKA](https://github.com/skuza-oss/vodka) `dsp.rs` |
| Angka float sangat kecil (denormal) dianggap nol (FTZ/DAZ) di thread game dan decoder XMA, seperti di konsol (`LARP_DENORMALS=keep` mematikan) | Optimasi CPU | VODKA `placement.rs` |
| Pemindaian controller SDL paling sering tiap 8 ms (status tombol tetap dibaca tiap 1 ms) | Optimasi CPU | larpcity `90f44c1` |
| View konstanta yang sama dibuat sekali per command list (`LARP_CONST_AT_CACHE=off` mematikan) | Optimasi CPU | larpcity `b2234fd` |
| `play.bat`: preset "Series S Nativo – Sem cortes" (tanpa pengurangan), FSR Native AA, FSR frame generation dengan perbaikan Larp-Navi (mobil tidak jadi gumpalan, bayangan mobil tidak berkedip, tepi layar, tanpa UI) | Setelan | Diuji 20-12: FSR Quality tidak menaikkan FPS (CPU-bound), XeSS-FG membuat tangan/kaki/mobil kabur |
| Cache, save dan log di luar drive C: (`..\VIllow-data\villow`), log tanpa kode warna, 5 run terakhir disimpan | Kemudahan | — |
| **Launcher `VIllow.exe`** gaya beranda PS5: Main, Siapkan shader, Pengaturan (grafis, game, folder, lanjutan, bahasa); mouse, keyboard dan controller; exe ~1,6 MB tanpa instalasi | Launcher | Kode di [`launcher/`](launcher/README.md), build `launcher\build-launcher.bat`; exe di paket rilis |
| `build.bat`: satu langkah build larp + menyalin file runtime; `package.bat`: paket rilis siap main | Kemudahan | — |
| `play-uji.bat F S P I`: switch uji untuk bug grafis | Alat uji | — |
| Riwayat frame generation dimulai ulang setelah jeda panjang, **juga untuk FSR** (aslinya hanya DLSS); ambang `LARP_FG_GAP_INTERVALS` (default 3, `2` juga menutup hitch 100–150 ms) | Frame gen | larpcity `0940e32`, `f538fc7` |
| Pacer frame generation: bagian akhir tunggu sebelum gambar ditampilkan bisa berupa spin tanpa kunci, jadi Present tepat waktu (`LARP_FG_SPIN_TAIL_US`, default 0 = mati; satu core sibuk selama bagian itu) | Frame gen | AMER `d553490` |
| Device removed terdeteksi seketika, deadlock xasync, dispatch dipotong ke batas 65.535 group, salinan texture lintas family lewat buffer, viewport/scissor kosong dipulihkan | Stabilitas | larpcity `c5f02f8`, `3c67d69`, `441178b`, `66837f4`, `abffd38`, `f275d4f` |
| Slot pager 4 KiB tidak dipakai ulang selama baca storage masih berjalan; budget kategori kecil (map/HP/UI) dipertahankan; slot descriptor di luar heap ditolak; pool record 48-byte 40k + penjaga overflow | Stabilitas | larpcity `19bda2e`, `6d2d5b5`, `d8c0d10`, `5617766`, `4f0dd24` |
| Shader: interpolasi input pixel yang tidak terpakai, shadow trace Wave32, flag atomik di shadow cascades; `build.bat` memakai shader pengganti hasil build ini | Shader | larpcity `f917e45`, `065d677` |
| Audit independen: setelan launcher yang tidak berpengaruh (kepadatan, mode layar), penulisan `settings.ini` yang aman, larp dijalankan tanpa `cmd.exe`, thread FTZ tidak lagi dianggap thread std oleh loader | Audit | VIllow |

**Dari VIllow lama di atas LumeGX 1.0.9-beta.1 (branch arsip `villow-1.0.9`):**
- log ke file dengan rotasi (`LARP_LOG_FILE`, `LARP_LOG_KEEP`), baris hitch (`LARP_HITCH_MS`), nama exe di log,
  laporan profiler `LARP_SAMPLE` ke log;
- pengatur beban adaptif saat hujan/polisi (`LARP_ADAPTIVE_LOAD`), build fat LTO;
- audit LumeGX 1.0.9-beta.1: race barrier di screen probes, pembacaan lampu di luar batas, default SSR, exposure guard
  untuk jalur FSR;
- optimasi yang diukur dan **tidak** dipakai (agar tidak diulang): keep-root mesh records (+0,2 fps), cache tabel
  descriptor identik (≤0,9 ms), heap pass tiap 2 frame (+0,2 fps).

Fitur penting yang sudah dibawa Larp-Navi sendiri: FastMesh (mesh shader diubah jadi vertex shader, 98% cakupan di
RDNA 1), async compute, manajemen VRAM 8 GB, perbaikan dasar air RX 5700 XT (v16.8), XeSS SR/FG, flight recorder.
Daftar kredit lengkap ada di [CREDITS.md](CREDITS.md); riwayat perubahan VIllow di
[CHANGELOG-VILLOW.md](CHANGELOG-VILLOW.md).

### Syarat
**Untuk main:**
- Windows 10/11 x64, GPU AMD RDNA 1 (diuji di RX 5700 XT 8 GB; kartu lain belum diuji);
- [Microsoft Visual C++ Redistributable 2015–2022 x64](https://aka.ms/vs/17/release/vc_redist.x64.exe);
- salinan game Anda sendiri (folder berisi `game_scarlett_master.exe` dan file `.rpf`);
- ruang kosong beberapa GB untuk cache shader.

**Untuk build:**
- [Rust](https://rustup.rs) lewat rustup (versi `1.98.1` dipasang otomatis dari `rust-toolchain.toml`);
- Visual Studio 2022 Build Tools: workload "Desktop development with C++" beserta Windows 10/11 SDK (memuat `dxc.exe`);
- PowerShell 5 (bawaan Windows) dan internet sekali (file FidelityFX SDK v2.4.0, lisensi MIT);
- paket rilis [Larp-Navi v16.7](https://github.com/kazin1898/Larp-Navi/releases/tag/v16.7)
  (`Larp-Navi-v16.7-RDNA1.zip`), sumber file runtime: Agility SDK (`D3D12\`), FSR (`fsr\`), XeSS (`xess\`),
  `shader-replace\`, `dxil.dll`;
- sekitar 10 GB ruang untuk folder `target\`.

### Cara build
1. Clone repositori ini, misalnya ke `E:\Games\VIllow`.
2. Unduh dan ekstrak `Larp-Navi-v16.7-RDNA1.zip`. Paling mudah di sebelah folder proyek:
   `E:\Games\Larp-Navi\Larp-Navi-v16.7-RDNA1`.
3. Jalankan **`build.bat`** (klik 2x), atau dengan folder paket di tempat lain:
   ```
   build.bat "D:\Unduhan\Larp-Navi-v16.7-RDNA1"
   ```
   Folder paket disimpan ke `runtime-dir.txt`, jadi build berikutnya cukup `build.bat`.
4. Hasilnya `target\villow\release\larp.exe` dengan file runtime di sampingnya. Build pertama sekitar 6–10 menit.

`build.bat` memakai `CARGO_TARGET_DIR=target\villow`, `RUSTFLAGS=-C target-cpu=x86-64-v3` (butuh CPU dengan AVX2:
Ryzen 1000+ / Intel Haswell+) dan profil release (fat LTO). **Tutup game sebelum build.**

### Cara main (paket rilis, tanpa build)
1. Unduh `VIllow-<versi>.zip` dari halaman Releases, klik kanan > Properties > **Unblock**, lalu ekstrak ke folder milik
   Anda di drive dengan ruang cukup (bukan *Program Files*, dan **bukan di dalam folder source VIllow**).
2. Buka **`VIllow.exe`**. Launcher memakai layar penuh dengan tab **Beranda** dan **Pengaturan**.
3. Tekan **Main**. Saat pertama, launcher menanyakan folder game Anda (yang berisi `game_scarlett_master.exe`); bisa juga
   diatur di **Pengaturan > Folder**.
4. **Sesi pertama lama**: sekitar 85.000 pipeline dikompilasi, dan beberapa menit pertama di dunia bisa ada objek gelap
   atau belum muncul. Setelah sesi pertama, tombol **Siapkan shader** membangun pipeline yang tercatat lalu keluar sendiri,
   sehingga sesi berikutnya mulai lebih cepat. Nilai performa dari sesi kedua.
5. Di dalam game: **F10** menu larp, **F9** overlay performa.

**Pengaturan di launcher:**
| Bagian | Isi |
|---|---|
| Grafis | Preset (Asli Series S tanpa pengurangan / Asli Series X / Optimal RDNA 1 yang lebih ringan), resolusi, upscaler dan modenya, ketajaman, frame generation (FSR 2x / XeSS 2x / mati), batas FPS, exposure, detail tekstur, kepadatan pejalan kaki dan lalu lintas, motion blur, layar penuh tanpa bingkai |
| Game | Video intro, mouse dan keyboard |
| Folder | Folder game, lokasi cache shader, lokasi save dan setelan, lokasi log, buka folder log |
| Lanjutan | Prioritas audio, FTZ/DAZ, cache view konstanta, kembalikan setelan disarankan |
| Launcher | Bahasa (Indonesia / English), setelah game ditutup (kembali / tutup launcher) |

Opsi game disimpan di `settings.ini` game (`<save>\7952987A\settings.ini`, file yang sama dengan menu F10), jadi launcher dan
menu F10 selalu sama. Preset, folder dan opsi lanjutan disimpan di `villow.ini` di samping `VIllow.exe`.
Kontrol: mouse; keyboard (panah, Enter, Esc, Q/E ganti tab); controller (D-pad/analog, A pilih, B kembali, LB/RB tab,
Back keluar). Di paket rilis, cache, save dan log ada di folder paket itu sendiri (`cache\`, `data\`, `logs\`), bisa
dipindah di Pengaturan > Folder. **Cadangkan `data\`** (save dan setelan).

**Config tetap (`villow.env`):** salin `villow.env.example` (ada di paket) menjadi **`villow.env`** di folder yang sama
dengan `VIllow.exe`. Launcher membacanya otomatis setiap kali Main / Siapkan shader ditekan. Satu `NAMA=nilai` per baris;
variabel `LARP_` di sana menang atas Pengaturan launcher dan `settings.ini` (barisnya tampil dengan tanda
`(villow.env)`), `LARP_CACHE_DIR` / `LARP_DATA_DIR` juga menjadi folder launcher, dan `VILLOW_GAME_DIR` /
`VILLOW_LOGS_DIR` mengatur folder game dan log. Isi contohnya sama dengan `play.bat`: 1080p, FSR Native AA, FSR frame
generation 2x. Kartu di Beranda menunjukkan `villow.env (n setelan)` bila file itu terbaca.

### Cara main (dari source)
Setelah `build.bat`, main dengan **`play.bat`** (folder game dari `game-dir.txt`, data di `..\VIllow-data\villow`).
Semua setelan di `play.bat` memakai `if not defined`, jadi bisa ditimpa dari jendela cmd, mis.
`set "LARP_UPSCALER_SCALE=quality"` lalu `play.bat`. Daftar variabel: [docs/environment-variables.md](docs/environment-variables.md).

**Launcher dari source:** `launcher\build-launcher.bat` membuat `VIllow.exe` di folder proyek (beberapa detik, memakai
`csc.exe` bawaan Windows). Di folder proyek, launcher memakai `target\villow\release\larp.exe` dan data di
`..\VIllow-data\villow`. Gambar latar (`background.png`) dan logo game (`logo-gta6.png`) adalah artwork resmi dan **tidak
ada di git**: letakkan sendiri di `launcher\assets\` sebelum build; tanpa itu launcher tetap jalan dengan latar polos.
Detail: [launcher/README.md](launcher/README.md).

**Skrip uji** (bukan untuk main harian): `play-uji.bat F S P` atau dengan `I` (`LARP_FG_SPIN_TAIL_US`, optional). Larp-Navi (sudah
default), `S` pantulan aspal basah lebih redup (`LARP_AMBIENT_SPECULAR=0.35`), `P` `LARP_ALIAS_CLEAR_UAV=all`, dan `I` `LARP_FG_SPIN_TAIL_US=1500` (pacer spin, opional, AMER `d553490`).
Mengganti setelan membuat loading pertama berikutnya lebih lama (daftar pipeline disusun ulang, shader tidak
dikompilasi ulang).

### Membuat paket rilis (untuk GitHub Releases)
1. `build.bat` (larp + file runtime), lalu **`package.bat [versi]`** (default `1.0`).
2. Hasilnya `dist\VIllow-<versi>\`, `dist\VIllow-<versi>.zip` dan `dist\SHA256SUMS.txt`. Unggah zip (dan `SHA256SUMS.txt`)
   ke Releases.

Isi zip (disusun `package.bat`, jangan zip folder main Anda sendiri):
| Isi | Asal | Kenapa |
|---|---|---|
| `VIllow.exe` | `launcher\build-launcher.bat` | Launcher |
| `bin\larp.exe` | `target\villow\release` | larp VIllow |
| `bin\dxil.dll`, `bin\msvcp140.dll`, `bin\D3D12\`, `bin\fsr\`, `bin\xess\`, `bin\shader-replace\` | paket Larp-Navi v16.7 (lewat `build.bat`) | Runtime: validator DXIL, runtime C++ (untuk PC tanpa VC++ Redistributable), Agility SDK, FSR, XeSS, shader pengganti |
| `README.md`, `LICENSE`, `CREDITS.md`, `CHANGELOG-VILLOW.md` | repositori ini | Dokumen dan lisensi GPL-3.0 |
| `villow.env.example` | `launcher\villow.env.example` | Contoh config tetap (disalin pengguna menjadi `villow.env`) |
| `licenses\`, `THIRD-PARTY-NOTICES.txt` | paket Larp-Navi v16.7 (`licenses\`, `THIRD-PARTY-NOTICES.txt` di folder paket itu) | Syarat lisensi DLL AMD, Intel dan Microsoft yang ikut disebarkan |

**Jangan** memasukkan `cache\`, `data\` (save), `logs\`, `villow.ini` dan `villow.env` milik Anda (berisi jalur folder Anda) atau `.pdb`.

### Frame generation dan upscaler: status
- **FSR** (yang dipakai): runtime sudah versi terbaru AMD (FSR SDK 2.4.0: frame generation 3.1.6, upscaler 4.1.2).
  FSR 4 / ML butuh RDNA 4.
- **XeSS**: XeSS SDK 3.0.2 membawa DLL yang sama dengan paket Larp-Navi (libxess 2.0.2, libxess_fg 1.3.1). Di kartu
  non-Intel paling banyak 2x.
- **DLSS / DLSS-FG / Reflex**: hanya NVIDIA RTX, tidak berlaku di RX 5700 XT.
- Riset berikutnya (dari FidelityFX SDK, Anti-Lag 2 SDK, OptiScaler): Anti-Lag 2 bersama FG, jangan menampilkan
  gambar interpolasi tepat setelah hitch, rumus pacing AMD, kunci konfigurasi FSR 3.1 (ghosting), async compute FG.

### Masalah yang diketahui
- **Bayangan/kabur saat bergerak** dari frame generation, karena FPS asli hanya ~15 (FG dirancang untuk dasar ~60).
  Dengan FSR FG + perbaikan Larp-Navi jauh berkurang, tapi tidak hilang total.
- **Foto di galeri HP**: sepertiga atas tampil sebagai noise berwarna (juga di Larp-Navi asli). Bukan dari alias pool
  (`P` tidak membantu). Kandidat perbaikan: slot pager yang dipakai ulang saat baca storage masih jalan (larpcity
  `19bda2e`, sudah di-port); belum diuji di game.
- **Perbandingan dengan video RX 5700 XT + Ryzen 5 3600 (25–30 fps di Larp-Navi):** Ryzen 5 3600 (Zen 2) sekitar
  15–25% lebih cepat per core di game yang dibatasi CPU dibanding Ryzen 5 2600; sisanya kemungkinan preset
  (Optimal RDNA 1 mengurangi NPC dan bayangan jauh).
- **Aspal basah dekat penyiram** bisa tampak putih susu (pantulan tanpa ray tracing). Uji dengan `play-uji.bat S`.
- Log berisi beberapa baris `larp_gpu::regions` (title membaca buffer milik GPU), bawaan Larp-Navi.
- Test `barriers::tests::compute_list_accepts_sanitized_enhanced_barriers_on_host_gpu` gagal di PC acuan, juga tanpa
  perubahan VIllow.

### Branch
- `main` = `villow`: VIllow di atas Larp-Navi `rdna1/v16.9` (dipakai sekarang).
- `villow-1.0.9`: arsip VIllow di atas LumeGX 1.0.9-beta.1 (skrip `playrxme*.bat`).

### Kredit dan lisensi
VIllow hanya mungkin berkat Larp-Navi (Caique, kazin1898), LarpCity, larp-nomesh-patch, LumeGX-RDNA1 (gabztoo,
SonicRaT), VODKA (skuza-oss), dan semua proyek di [CREDITS.md](CREDITS.md). SDK pihak ketiga (tidak disertakan):
AMD FidelityFX SDK (MIT), Intel XeSS / XeSS-FG / XeLL, Microsoft DirectX 12 Agility SDK.
Lisensi: **GNU General Public License v3.0 or later** ([LICENSE](LICENSE)).

---

## English

### What is VIllow?
VIllow is a community fork of [Larp-Navi](https://github.com/kazin1898/Larp-Navi) (itself built on
[LarpCity](https://github.com/larpcity/larp) + [larp-nomesh-patch](https://github.com/cgz12345/larp-nomesh-patch))
with one goal: **make GTA VI (your own Xbox Series copy) playable on low-end and mid-range PCs**:
- a **stable** real frame rate, with 2x frame generation on top for smooth presentation;
- **no quality cuts**: crowds, traffic, draw distance, shadows and lighting stay as the game made them;
- every change is **measured first** (A/B from `play.log`) and kept only when it helps.

Reference PC: **Ryzen 5 2600** (6 cores / 12 threads), **RX 5700 XT 8 GB** (RDNA 1: no mesh shaders, no ray
tracing), 16 GB DDR4-2667, a 1366x768 display. On such a PC the game is **CPU-bound**.

### Measured results (20/12/2026, same city route, 2x frame generation)
Real game frames per second (generated frames not counted), grouped by draws per frame, only after every pipeline
was built:

| Draws per frame | Old VIllow (LumeGX 1.0.9) | Larp-Navi v16.7 | **VIllow (now)** |
|---|---|---|---|
| 1,500–3,500 (light) | 19.0 fps | 20.0 fps | **18.4–19.7 fps** |
| 3,500–4,500 | 14.7 fps | 16.9 fps | **15.6–17.1 fps** |
| 4,500–5,500 | 13.5 fps | 16.1 fps | **15.7–15.8 fps** |
| 5,500+ (dense city, rain, police) | 12.4 fps | 15.8 fps | **14.6–14.7 fps** |

With 2x frame generation the screen shows about 30–40 fps. A real 25 fps in the dense city needs a faster CPU (e.g.
a Ryzen 5 5600 / 5700X3D on the same AM4 board).

### What VIllow adds and fixes
**On top of Larp-Navi `rdna1/v16.9` (branch `main` / `villow`):**
| Change | Kind | Origin / reference |
|---|---|---|
| Convolution reverb skips work on silence; identical output values (tested) | CPU | Idea from [VODKA](https://github.com/skuza-oss/vodka) `dsp.rs` |
| Denormal floats flushed to zero (FTZ/DAZ) on title threads and the XMA decoder, as on the console (`LARP_DENORMALS=keep` turns it off) | CPU | VODKA `placement.rs` |
| SDL controller scan at most every 8 ms (pad state still read every 1 ms) | CPU | larpcity `90f44c1` |
| Stable constant views made once per command list (`LARP_CONST_AT_CACHE=off` turns it off) | CPU | larpcity `b2234fd` |
| `play.bat`: "Series S Nativo – Sem cortes" preset (no cuts), FSR Native AA, FSR frame generation with Larp-Navi's fixes (no car blobs, steady car shadow, screen edges, HUD-less) | Settings | Tested 20/12: FSR Quality gave no fps (CPU-bound), XeSS-FG smeared limbs and cars |
| Cache, saves and logs off drive C: (`..\VIllow-data\villow`), logs without colour codes, last five runs kept | Convenience | — |
| **`VIllow.exe` launcher** in the style of the PS5 home page: Play, Prepare shaders, Settings (graphics, game, folders, advanced, language); mouse, keyboard and controller; ~1.6 MB exe, no install | Launcher | Code in [`launcher/`](launcher/README.md), built by `launcher\build-launcher.bat`; the exe ships in the release package |
| `build.bat`: one-step larp build plus runtime files; `package.bat`: a ready-to-play release package | Convenience | — |
| `play-uji.bat F S P I`: test switches for graphics bugs | Test tool | — |
| Frame generation starts its history again after long gaps, **FSR too** (upstream: DLSS only); threshold `LARP_FG_GAP_INTERVALS` (default 3, `2` also covers 100–150 ms hitches) | Frame gen | larpcity `0940e32`, `f538fc7` |
| Frame generation pacer: the tail before each picture can spin without the lock, so the Present lands on time (`LARP_FG_SPIN_TAIL_US`, default 0 = off; one core busy for that tail) | Frame gen | AMER `d553490` |
| Device removal seen at once, xasync self-deadlock, dispatches cut to 65,535 groups, cross-family texture copies through a buffer, explicitly empty viewport/scissor restored | Stability | larpcity `c5f02f8`, `3c67d69`, `441178b`, `66837f4`, `abffd38`, `f275d4f` |
| 4 KiB pager slots not reused while a storage read still writes them; small stream categories (map/phone/UI) kept; descriptor slots past the heap refused; 48-byte record pool 40k + overflow guard | Stability | larpcity `19bda2e`, `6d2d5b5`, `d8c0d10`, `5617766`, `4f0dd24` |
| Shaders: unused packed pixel inputs' interpolation, Wave32 shadow trace, atomic flags in shadow cascades; `build.bat` uses this build's replacement shaders | Shaders | larpcity `f917e45`, `065d677` |
| Independent audit: launcher settings that reached nothing (density, window mode), safe `settings.ini` writes, larp started without `cmd.exe`, FTZ title threads no longer taken for std threads by the loader | Audit | VIllow |

**From the old VIllow on LumeGX 1.0.9-beta.1 (archive branch `villow-1.0.9`):**
- log file with rotation (`LARP_LOG_FILE`, `LARP_LOG_KEEP`), hitch lines (`LARP_HITCH_MS`), the executable in the log,
  the `LARP_SAMPLE` profiler report in the log;
- adaptive load for rain and police scenes (`LARP_ADAPTIVE_LOAD`), fat LTO build;
- an audit of LumeGX 1.0.9-beta.1: a screen-probe barrier race, lamp reads past their views, the SSR default, the
  exposure guard on the FSR path;
- optimizations measured and **not** kept (so nobody repeats them): keep-root mesh records (+0.2 fps), identical
  descriptor table cache (≤0.9 ms), heap pass every second frame (+0.2 fps).

Important features Larp-Navi itself brings: FastMesh (mesh shaders lowered to vertex shaders, 98% coverage on RDNA 1),
async compute, 8 GB VRAM management, the RX 5700 XT water fix (v16.8), XeSS SR/FG, the flight recorder. Full credits in
[CREDITS.md](CREDITS.md); VIllow's change history in [CHANGELOG-VILLOW.md](CHANGELOG-VILLOW.md).

### Requirements
**To play:**
- Windows 10/11 x64, an AMD RDNA 1 GPU (tested on an RX 5700 XT 8 GB; other cards untested);
- the [Microsoft Visual C++ Redistributable 2015–2022 x64](https://aka.ms/vs/17/release/vc_redist.x64.exe);
- your own copy of the game (the folder with `game_scarlett_master.exe` and the `.rpf` files);
- a few GB of free space for the shader cache.

**To build:**
- [Rust](https://rustup.rs) through rustup (`1.98.1` is installed automatically from `rust-toolchain.toml`);
- Visual Studio 2022 Build Tools: "Desktop development with C++" with a Windows 10/11 SDK (which has `dxc.exe`);
- PowerShell 5 (part of Windows) and internet once (FidelityFX SDK v2.4.0 files, MIT license);
- the [Larp-Navi v16.7](https://github.com/kazin1898/Larp-Navi/releases/tag/v16.7) release package
  (`Larp-Navi-v16.7-RDNA1.zip`), the source of the runtime files: Agility SDK (`D3D12\`), FSR (`fsr\`), XeSS
  (`xess\`), `shader-replace\`, `dxil.dll`;
- about 10 GB of space for `target\`.

### How to build
1. Clone this repository, e.g. to `E:\Games\VIllow`.
2. Download and extract `Larp-Navi-v16.7-RDNA1.zip`. Easiest next to the project folder:
   `E:\Games\Larp-Navi\Larp-Navi-v16.7-RDNA1`.
3. Run **`build.bat`** (double-click), or with the package elsewhere:
   ```
   build.bat "D:\Downloads\Larp-Navi-v16.7-RDNA1"
   ```
   The package folder is saved to `runtime-dir.txt`, so later builds need only `build.bat`.
4. The result is `target\villow\release\larp.exe` with its runtime files beside it. The first build takes about
   6–10 minutes.

`build.bat` uses `CARGO_TARGET_DIR=target\villow`, `RUSTFLAGS=-C target-cpu=x86-64-v3` (needs an AVX2 CPU: Ryzen 1000+
/ Intel Haswell+) and the release profile (fat LTO). **Close the game before building.**

### How to play (release package, no build)
1. Download `VIllow-<version>.zip` from Releases, right-click > Properties > **Unblock**, and extract it to a folder you
   own on a drive with enough space (not *Program Files*, and **not inside the VIllow source folder**).
2. Open **`VIllow.exe`**. The launcher is full screen, with a **Home** and a **Settings** tab.
3. Press **Play**. The first time, the launcher asks for your game folder (the one with `game_scarlett_master.exe`); it can
   also be set in **Settings > Folders**.
4. **The first session is slow**: about 85,000 pipelines are compiled, and the first minutes in the world can show dark or
   missing objects. After the first session, **Prepare shaders** builds the pipelines listed so far and exits by itself,
   so the next session starts faster. Judge performance from the second session.
5. In the game: **F10** opens the larp menu, **F9** the performance overlay.

**Launcher settings:**
| Section | Contents |
|---|---|
| Graphics | Preset (Native Series S, no cuts / Native Series X / RDNA 1 optimized, lighter), resolution, upscaler and its mode, sharpening, frame generation (FSR 2x / XeSS 2x / off), frame-rate cap, exposure, texture detail, crowd and traffic density, motion blur, borderless fullscreen |
| Game | Intro video, mouse and keyboard |
| Folders | Game folder, shader cache location, saves and settings location, logs location, open the logs folder |
| Advanced | Audio priority, FTZ/DAZ, constant view cache, restore recommended settings |
| Launcher | Language (Indonesian / English), after the game closes (back / close the launcher) |

Game options are saved in the game's `settings.ini` (`<saves>\7952987A\settings.ini`, the same file the F10 menu writes), so
the launcher and the F10 menu always agree. The preset, folders and advanced options are saved in `villow.ini` beside
`VIllow.exe`. Controls: mouse; keyboard (arrows, Enter, Esc, Q/E switch tabs); controller (D-pad/stick, A select, B back,
LB/RB tabs, Back quit). In a release package the cache, saves and logs live in the package folder itself (`cache\`,
`data\`, `logs\`) and can be moved in Settings > Folders. **Back up `data\`** (saves and settings).

**Fixed config (`villow.env`):** copy `villow.env.example` (in the package) to **`villow.env`** in the folder of
`VIllow.exe`. The launcher reads it by itself each time Play / Prepare shaders is pressed. One `NAME=value` per line;
its `LARP_` variables win over the launcher's Settings and `settings.ini` (those rows show `(villow.env)`),
`LARP_CACHE_DIR` / `LARP_DATA_DIR` also become the launcher's folders, and `VILLOW_GAME_DIR` / `VILLOW_LOGS_DIR` set the
game and log folders. The example matches `play.bat`: 1080p, FSR Native AA, FSR frame generation 2x. The Home card shows
`villow.env (n settings)` when the file is read.

### How to play (from source)
After `build.bat`, play with **`play.bat`** (game folder from `game-dir.txt`, data in `..\VIllow-data\villow`). Every setting in `play.bat` uses
`if not defined`, so it can be overridden from a cmd window, e.g. `set "LARP_UPSCALER_SCALE=quality"` then `play.bat`.
Variable reference: [docs/environment-variables.md](docs/environment-variables.md).

**Launcher from source:** `launcher\build-launcher.bat` makes `VIllow.exe` in the project folder (a few seconds, with
Windows' own `csc.exe`). In the project folder the launcher uses `target\villow\release\larp.exe` and data in
`..\VIllow-data\villow`. The background picture (`background.png`) and the game's logo (`logo-gta6.png`) are official
artwork and **not in git**: put them into `launcher\assets\` yourself before building; without them the launcher still
works with a plain background. Details: [launcher/README.md](launcher/README.md).

**Test script** (not for everyday play): `play-uji.bat F S P` or with `I` (`LARP_FG_SPIN_TAIL_US`, optional). `F` Larp-Navi's FSR frame generation (already the
default), `S` dimmer wet-asphalt reflections (`LARP_AMBIENT_SPECULAR=0.35`), `P` `LARP_ALIAS_CLEAR_UAV=all`, and `I` `LARP_FG_SPIN_TAIL_US=1500` (pacer spin, optional, AMER `d553490`). Changing
settings makes the next first load longer (the pipeline list is rebuilt; shaders are not recompiled).

### Making a release package (for GitHub Releases)
1. `build.bat` (larp + runtime files), then **`package.bat [version]`** (default `1.0`).
2. The result is `dist\VIllow-<version>\`, `dist\VIllow-<version>.zip` and `dist\SHA256SUMS.txt`. Upload the zip (and
   `SHA256SUMS.txt`) to Releases.

Zip contents (assembled by `package.bat`; do not zip the folder you play from):
| Contents | From | Why |
|---|---|---|
| `VIllow.exe` | `launcher\build-launcher.bat` | The launcher |
| `bin\larp.exe` | `target\villow\release` | VIllow's larp |
| `bin\dxil.dll`, `bin\msvcp140.dll`, `bin\D3D12\`, `bin\fsr\`, `bin\xess\`, `bin\shader-replace\` | the Larp-Navi v16.7 package (through `build.bat`) | Runtime: DXIL validator, C++ runtime (for PCs without the VC++ Redistributable), Agility SDK, FSR, XeSS, replacement shaders |
| `README.md`, `LICENSE`, `CREDITS.md`, `CHANGELOG-VILLOW.md` | this repository | Documents and the GPL-3.0 license |
| `villow.env.example` | `launcher\villow.env.example` | Example fixed config (users copy it to `villow.env`) |
| `licenses\`, `THIRD-PARTY-NOTICES.txt` | the Larp-Navi v16.7 package (`licenses\`, `THIRD-PARTY-NOTICES.txt` in that package's folder) | License terms of the AMD, Intel and Microsoft DLLs redistributed |

**Do not** include `cache\`, `data\` (saves), `logs\`, your own `villow.ini` and `villow.env` (they hold your folders' paths) or `.pdb` files.

### Frame generation and upscalers: status
- **FSR** (in use): the runtime is AMD's latest (FSR SDK 2.4.0: frame generation 3.1.6, upscaler 4.1.2). FSR 4 / ML
  needs RDNA 4.
- **XeSS**: the XeSS 3.0.2 SDK ships the same DLLs as the Larp-Navi package (libxess 2.0.2, libxess_fg 1.3.1). At most
  2x on non-Intel cards.
- **DLSS / DLSS-FG / Reflex**: NVIDIA RTX only; not on an RX 5700 XT.
- Next research (from the FidelityFX SDK, the Anti-Lag 2 SDK, OptiScaler): Anti-Lag 2 alongside frame generation, no
  interpolated picture right after a hitch, AMD's pacing formula, FSR 3.1 configure keys (ghosting), async-compute FG.

### Known issues
- **Ghosting while moving** from frame generation, since the real frame rate is only ~15 (FG is designed for a base
  around 60). Much reduced with FSR FG and Larp-Navi's fixes, not gone.
- **Phone gallery photos**: the top third shows as coloured noise (also in the original Larp-Navi). Not the alias pool
  (`P` does not help). Candidate fix: pager slots reused while a storage read still writes them (larpcity `19bda2e`,
  ported); not yet tested in game.
- **Compared with an RX 5700 XT + Ryzen 5 3600 video (25–30 fps on Larp-Navi):** a Ryzen 5 3600 (Zen 2) is about 15–25%
  faster per core than a Ryzen 5 2600 in CPU-bound games; the rest is likely the preset (RDNA 1 optimized cuts people
  and far shadows).
- **Wet asphalt near sprinklers** can look milky white (reflections without ray tracing). Test with `play-uji.bat S`.
- The log has a few `larp_gpu::regions` lines (the title reading a buffer the GPU owns), as in Larp-Navi.
- The test `barriers::tests::compute_list_accepts_sanitized_enhanced_barriers_on_host_gpu` fails on the reference PC,
  also without VIllow's changes.

### Branches
- `main` = `villow`: VIllow on Larp-Navi `rdna1/v16.9` (current).
- `villow-1.0.9`: archive of VIllow on LumeGX 1.0.9-beta.1 (`playrxme*.bat` scripts).

### Credits and license
VIllow is only possible thanks to Larp-Navi (Caique, kazin1898), LarpCity, larp-nomesh-patch, LumeGX-RDNA1 (gabztoo,
SonicRaT), VODKA (skuza-oss), and every project in [CREDITS.md](CREDITS.md). Third-party SDKs (not bundled): AMD
FidelityFX SDK (MIT), Intel XeSS / XeSS-FG / XeLL, Microsoft DirectX 12 Agility SDK.
License: **GNU General Public License v3.0 or later** ([LICENSE](LICENSE)).
