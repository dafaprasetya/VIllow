@echo off
setlocal
cd /d "%~dp0"
rem VIllow build: larp.exe (release, fat LTO, -C target-cpu=x86-64-v3) ke target\villow\release, lalu file
rem runtime di sampingnya. Pakai:
rem   build.bat                      build, file runtime dari paket Larp-Navi (runtime-dir.txt atau
rem                                  ..\Larp-Navi\Larp-Navi-v16.7-RDNA1)
rem   build.bat "D:\Larp-Navi-v16.7-RDNA1"   sama, dengan folder paket Larp-Navi itu (disimpan ke runtime-dir.txt)
rem Butuh: Rust (rustup; versi diambil dari rust-toolchain.toml), Visual Studio 2022 Build Tools (C++ dan
rem Windows 10/11 SDK, yang memuat dxc.exe), internet sekali untuk file FidelityFX SDK v2.4.0.
rem Tutup game sebelum build (exe dikunci selama game berjalan).

set "ROOT=%~dp0"
set "OUT=%ROOT%target\villow\release"

where cargo >nul 2>nul
if errorlevel 1 (
  echo cargo tidak ditemukan. Pasang Rust dari https://rustup.rs lalu buka jendela baru. 1>&2
  goto fail
)
rem dxc.exe: DXC, else the newest Windows 10/11 SDK's, else PATH (as crates\larp-gpu\build.rs looks).
powershell -NoProfile -Command "if ($env:DXC -or (Get-ChildItem 'C:\Program Files (x86)\Windows Kits\10\bin\*\x64\dxc.exe' -ErrorAction SilentlyContinue) -or (Get-Command dxc -ErrorAction SilentlyContinue)) { exit 0 } else { exit 1 }"
if errorlevel 1 (
  echo dxc.exe tidak ditemukan. Pasang Windows 10/11 SDK lewat Visual Studio Installer, atau set DXC=path\dxc.exe. 1>&2
  goto fail
)

rem --- Game masih berjalan dari build ini? ---
powershell -NoProfile -Command "if (Get-Process larp -ErrorAction SilentlyContinue | Where-Object { $_.Path -like '%OUT%\*' }) { exit 1 }"
if errorlevel 1 (
  echo larp.exe dari target\villow masih berjalan: tutup game dulu. 1>&2
  goto fail
)

rem --- Folder paket rilis Larp-Navi (sumber file runtime) ---
set "RUNTIME="
if "%~1"=="" goto runtime_saved
set "RUNTIME=%~1"
> "%ROOT%runtime-dir.txt" echo %~1
:runtime_saved
if not defined RUNTIME if exist "%ROOT%runtime-dir.txt" set /p RUNTIME=<"%ROOT%runtime-dir.txt"
if not defined RUNTIME set "RUNTIME=%ROOT%..\Larp-Navi\Larp-Navi-v16.7-RDNA1"
set "RUNTIME_BIN=%RUNTIME%\bin"
if not exist "%RUNTIME_BIN%\D3D12\D3D12Core.dll" if exist "%RUNTIME%\D3D12\D3D12Core.dll" set "RUNTIME_BIN=%RUNTIME%"

rem --- FidelityFX SDK v2.4.0 (MIT): 13 file shader untuk patch frame generation, diambil sekali ---
set "FFX=%ROOT%target\ffx-sdk-v2.4.0"
if not exist "%FFX%\Kits" (
  echo Mengambil file FidelityFX SDK v2.4.0 ...
  powershell -NoProfile -ExecutionPolicy Bypass -File "%ROOT%tools\fetch-ffx.ps1" -Dest "%FFX%"
  if errorlevel 1 (
    echo tools\fetch-ffx.ps1 gagal ^(butuh internet sekali^). 1>&2
    goto fail
  )
)

rem --- Shader pengganti: apps\larp\build.rs mengompilasi shaders\replace\ ke target\shader-replace\. Folder itu
rem     bisa berisi sisa build lain (misalnya build LumeGX lama): sekali dikosongkan supaya isinya persis sumber ini. ---
set "REPLACE=%ROOT%target\shader-replace"
if exist "%REPLACE%" if not exist "%REPLACE%\.villow-source" (
  echo Shader pengganti lama dihapus, dikompilasi ulang dari shaders\replace ...
  rmdir /s /q "%REPLACE%"
)

rem --- Build ---
set "CARGO_TARGET_DIR=%ROOT%target\villow"
set "RUSTFLAGS=-C target-cpu=x86-64-v3"
set "LARP_FFX_DIR=%FFX%"
echo Build larp.exe ^(release, fat LTO; bisa 6-10 menit^) ...
cargo build --release -p larp
if errorlevel 1 (
  echo cargo build gagal. 1>&2
  goto fail
)
if exist "%REPLACE%" (
  > "%REPLACE%\.villow-source" echo shaders\replace dari repositori VIllow
  rem Shader pengganti di samping larp.exe = hasil build ini, bukan salinan dari paket Larp-Navi, supaya
  rem perbaikan di shaders\replace ikut terpakai.
  robocopy "%REPLACE%" "%OUT%\shader-replace" /MIR /XF .villow-source /NFL /NDL /NJH /NJS /NP >nul
  if errorlevel 8 (
    echo Gagal menyalin shader pengganti ke %OUT%\shader-replace. 1>&2
    goto fail
  )
  echo shader-replace: hasil build ini
)

rem --- File runtime di samping larp.exe (yang belum ada saja) ---
if not exist "%RUNTIME_BIN%\D3D12\D3D12Core.dll" (
  echo.
  echo PERINGATAN: paket Larp-Navi tidak ditemukan di "%RUNTIME%". 1>&2
  echo Unduh Larp-Navi-v16.7-RDNA1.zip dari https://github.com/kazin1898/Larp-Navi/releases/tag/v16.7, 1>&2
  echo ekstrak, lalu jalankan: build.bat "folder-hasil-ekstrak" 1>&2
  goto built
)
for %%D in (D3D12 fsr xess) do (
  if not exist "%OUT%\%%D" (
    xcopy /E /I /Q /Y "%RUNTIME_BIN%\%%D" "%OUT%\%%D" >nul
    echo disalin: %%D
  )
)
for %%F in (dxil.dll msvcp140.dll) do (
  if not exist "%OUT%\%%F" if exist "%RUNTIME_BIN%\%%F" (
    copy /Y "%RUNTIME_BIN%\%%F" "%OUT%\%%F" >nul
    echo disalin: %%F
  )
)

:built
echo.
echo Selesai: %OUT%\larp.exe
echo Main: play.bat (atau launcher VIllow.exe dari paket rilis)
exit /b 0

:fail
pause
exit /b 1
