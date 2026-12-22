@echo off
setlocal
cd /d "%~dp0"
rem VIllow: main harian (GTA VI di PC kentang / mid-range, diuji di RX 5700 XT + Ryzen 5 2600).
rem Setelan dasar = preset Larp-Navi "Xbox Series S NATIVO - Sem cortes" (tanpa pengurangan NPC,
rem lalu lintas atau bayangan) dengan ukuran MeshEmu v16.9, ditambah pilihan VIllow:
rem   - FSR Native AA (render 1920x1080, diperkecil ke layar: anti-aliasing paling halus). Uji 20-12:
rem     Quality menurunkan kartu dari ~94% ke ~76% sibuk tapi FPS tidak naik (adegan padat 14,7 vs 15,8
rem     fps Native): batasnya CPU, jadi Native tidak memakan FPS.
rem   - FSR frame generation 2x dengan perbaikan khusus FSR FG milik Larp-Navi (LARP_FG_CAR_FIX,
rem     LARP_FG_CAR_SHADOW, LARP_FG_EDGE_FIX, LARP_FG_HUDLESS, semuanya on). Uji 20-12 (play-uji.bat F):
rem     mobil dan tangan/kaki tidak lagi jadi gumpalan seperti dengan XeSS-FG. XeSS-FG tetap bisa:
rem     set "LARP_FRAME_GENERATOR=xess" dan set "LARP_XESS_FG=2" sebelum menjalankan.
rem Exe dan file runtime: target\villow\release (build.bat). Folder game: game-dir.txt (diminta sekali).
rem Cache, data (save) dan log: ..\VIllow-data\villow, di sebelah folder proyek (tidak di C:).
rem Semua nilai memakai "if not defined": set dulu di jendela cmd untuk menimpanya.

set "VILLOW_BIN=%~dp0target\villow\release"
set "LARP=%VILLOW_BIN%\larp.exe"
if not exist "%LARP%" (
  echo Belum ada build: %LARP% 1>&2
  echo Jalankan build.bat dulu. 1>&2
  pause
  exit /b 3
)
if not exist "%VILLOW_BIN%\D3D12\D3D12Core.dll" (
  echo File runtime belum ada di %VILLOW_BIN% ^(D3D12, fsr, xess, shader-replace, dxil.dll^). 1>&2
  echo Jalankan build.bat dulu: ia menyalinnya dari paket rilis Larp-Navi. 1>&2
  pause
  exit /b 3
)

rem --- Folder game (yang berisi game_scarlett_master.exe): game-dir.txt, else ..\_game, else ditanya ---
set "GAME_DIR="
if exist "%~dp0game-dir.txt" set /p GAME_DIR=<"%~dp0game-dir.txt"
if not defined GAME_DIR if exist "%~dp0..\_game\game_scarlett_master.exe" set "GAME_DIR=%~dp0..\_game"
:ask_game
if defined GAME_DIR if exist "%GAME_DIR%\game_scarlett_master.exe" goto game_ok
echo Folder game belum diketahui atau tidak berisi game_scarlett_master.exe.
set "GAME_DIR="
set /p GAME_DIR=Tempel folder game Anda lalu Enter: 
if not defined GAME_DIR exit /b 3
set "GAME_DIR=%GAME_DIR:"=%"
if not exist "%GAME_DIR%\game_scarlett_master.exe" goto ask_game
> "%~dp0game-dir.txt" echo %GAME_DIR%
:game_ok
set "TITLE=%GAME_DIR%\game_scarlett_master.exe"
set "VILLOW_DATA=%~dp0..\VIllow-data\villow"
if not defined LARP_CACHE_DIR set "LARP_CACHE_DIR=%VILLOW_DATA%\cache"
if not defined LARP_DATA_DIR set "LARP_DATA_DIR=%VILLOW_DATA%\data"
set "LOGS=%VILLOW_DATA%\logs"
if not exist "%LOGS%" mkdir "%LOGS%"

rem --- Seperti bin\launch.ps1 Larp-Navi ---
set "LARP_FSR_PATH=%VILLOW_BIN%\fsr"
set "LARP_XESS_PATH=%VILLOW_BIN%\xess"
set "LARP_DLSS_PATH=%VILLOW_BIN%\dlss"
if not defined LARP_DS_TRIGGERS set "LARP_DS_TRIGGERS=1"
if not defined LARP_PROMPTS set "LARP_PROMPTS=auto"

rem --- Preset Series S NATIVO - Sem cortes (LarpNaviCore.cs v16.9) ---
if not defined LARP_PIPELINE_NO_HOLD set "LARP_PIPELINE_NO_HOLD=1"
if not defined LARP_PIPELINE_WAIT_MS set "LARP_PIPELINE_WAIT_MS=4"
if not defined LARP_PRELOAD_THREADS set "LARP_PRELOAD_THREADS=6"
if not defined LARP_LASTING_LIVE_WAIT_MS set "LARP_LASTING_LIVE_WAIT_MS=16"
if not defined LARP_CULL_FIRST set "LARP_CULL_FIRST=1"
if not defined LARP_MESH_FAST set "LARP_MESH_FAST=1"
if not defined LARP_MESH_FAST_AMD set "LARP_MESH_FAST_AMD=1"
if not defined LARP_MESH_EMU_SYNC set "LARP_MESH_EMU_SYNC=precise"
if not defined LARP_MESH_EMU_MB set "LARP_MESH_EMU_MB=6"
if not defined LARP_MESH_COMPACT_MB set "LARP_MESH_COMPACT_MB=4"
if not defined LARP_MESH_EMU_RING set "LARP_MESH_EMU_RING=32"
if not defined LARP_MESH_ROOT_DELTA set "LARP_MESH_ROOT_DELTA=1"
if not defined LARP_OPT_SKIP_UNTOUCHED_LISTS set "LARP_OPT_SKIP_UNTOUCHED_LISTS=0"
if not defined LARP_EMPTY_WALKS set "LARP_EMPTY_WALKS=1"
if not defined LARP_SKIP_NORT_PROBES set "LARP_SKIP_NORT_PROBES=0"
if not defined LARP_AMBIENT_HYBRID set "LARP_AMBIENT_HYBRID=0"
if not defined LARP_AMBIENT_SHADE set "LARP_AMBIENT_SHADE=0"
if not defined LARP_AMBIENT_CHROMA_SCRUB set "LARP_AMBIENT_CHROMA_SCRUB=1"
if not defined LARP_PAGER_BACKOFF set "LARP_PAGER_BACKOFF=1"
if not defined LARP_SUBRENDER_WORKERS set "LARP_SUBRENDER_WORKERS=5"
if not defined LARP_ASYNC_COMPUTE set "LARP_ASYNC_COMPUTE=1"
if not defined LARP_BARRIER_MERGE set "LARP_BARRIER_MERGE=1"
if not defined LARP_SHADOW_SLABS set "LARP_SHADOW_SLABS=1"
if not defined LARP_COMPACT_TEXTURES set "LARP_COMPACT_TEXTURES=1"
if not defined LARP_SHED_DXIL set "LARP_SHED_DXIL=1"
if not defined LARP_STREAM_NATIVE_POOL set "LARP_STREAM_NATIVE_POOL=1"
if not defined LARP_RDNA_FLOAT set "LARP_RDNA_FLOAT=1"
if not defined LARP_F16_HW_CVT set "LARP_F16_HW_CVT=1"
if not defined LARP_NATIVE_F16 set "LARP_NATIVE_F16=1"
if not defined LARP_COHERENT_VIEWS set "LARP_COHERENT_VIEWS=smart"
if not defined LARP_XESS_SANITIZE set "LARP_XESS_SANITIZE=1"
if not defined LARP_CARD_TIMES set "LARP_CARD_TIMES=0"

rem --- Gambar dan frame generation (pilihan VIllow) ---
if not defined LARP_RESOLUTION set "LARP_RESOLUTION=1920x1080"
if not defined LARP_UPSCALER set "LARP_UPSCALER=fsr"
if not defined LARP_UPSCALER_SCALE set "LARP_UPSCALER_SCALE=native"
if not defined LARP_FRAME_GENERATOR set "LARP_FRAME_GENERATOR=fsr"
if not defined LARP_FRAME_GENERATION set "LARP_FRAME_GENERATION=2x"
rem XeSS-FG hanya bila diminta (LARP_XESS_FG=2..4 menggantikan FSR FG).

rem --- Log: logs\play.log tanpa kode warna (NO_COLOR), run sebelumnya play.1.log .. play.4.log ---
set "NO_COLOR=1"
set "LOG=%LOGS%\play.log"
if exist "%LOGS%\play.4.log" del "%LOGS%\play.4.log"
if exist "%LOGS%\play.3.log" ren "%LOGS%\play.3.log" play.4.log
if exist "%LOGS%\play.2.log" ren "%LOGS%\play.2.log" play.3.log
if exist "%LOGS%\play.1.log" ren "%LOGS%\play.1.log" play.2.log
if exist "%LOG%" ren "%LOG%" play.1.log

echo game: %TITLE% (Xbox Series S)
echo log:  %LOG%
"%LARP%" run "%TITLE%" --execute --console series-s -- -skipToIIS > "%LOG%" 2>&1
set "RC=%errorlevel%"
echo exit %RC%
exit /b %RC%
