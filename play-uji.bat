@echo off
setlocal
cd /d "%~dp0"
rem Uji perbaikan bug grafis (SCREENSHOT 20-12) di atas play.bat. Huruf bisa digabung:
rem   play-uji.bat F S P I B   (B = fade ghost FG dinyalakan, untuk membandingkan; default mati sejak 24-12)
rem   F  frame generation FSR milik Larp-Navi (sudah default di play.bat sejak 20-12; huruf ini tetap ada)
rem      (LARP_FG_CAR_FIX mobil tidak meninggalkan jejak, LARP_FG_CAR_SHADOW bayangan mobil,
rem      LARP_FG_EDGE_FIX tepi layar, LARP_FG_HUDLESS tanpa UI)
rem   S  pantulan "langit" tanpa ray tracing lebih redup: LARP_AMBIENT_SPECULAR=0.35 (default 0.75),
rem      untuk aspal basah yang putih susu
rem   P  LARP_ALIAS_CLEAR_UAV=all: texture alias pool yang dibuang game di-clear juga lewat UAV,
rem      untuk foto HP yang rusak sepertiga atas
rem   T  LARP_PHOTO_TRACE=1: log foto HP (item readback) + tumpukan alias pool, untuk melacak foto rusak;
rem      juga semua akses GPU ke memori foto (baris "photo watch:") dan dump mentah .rgba ke logs\photo
rem      (LARP_PHOTO_TRACE_DIR)
rem   A  LARP_ALIAS_STRICT=1: anggota alias pool hanya ditumpuk di host bila berbagi byte (bukan hanya
rem      halaman 64 KiB) di konsol; makan VRAM lebih, uji A/B foto HP
rem   N  LARP_ALIAS_SHARE=0: alias pool tidak berbagi memori sama sekali (VRAM +~1 GB), uji pembuktian foto HP
rem   U  LARP_UPLOAD_SINGLEFLIGHT=1: miss upload arena digabung (larpcity e9f4282), A/B FPS/hitch
rem   R  LARP_ITEM_COPY_BARRIER=1: barrier global sebelum foto HP disalin ke buffer yang dibaca CPU,
rem      perbaikan foto rusak sepertiga atas (blok DCC terkompresi terbaca mentah; terbukti di probe kartu)
rem Catatan: setelan yang berbeda dari run sebelumnya membuat larp menyusun ulang daftar pipeline
rem (loading lebih lama sekali, shader tidak dikompilasi ulang).

set "MODES="
:next
if "%~1"=="" goto run
if /i "%~1"=="F" (
  set "LARP_FRAME_GENERATOR=fsr"
  set "LARP_FRAME_GENERATION=2x"
  set "LARP_XESS_FG=-"
  set "MODES=%MODES% F"
  shift
  goto next
)
if /i "%~1"=="S" (
  set "LARP_AMBIENT_SPECULAR=0.35"
  set "MODES=%MODES% S"
  shift
  goto next
)
if /i "%~1"=="P" (
  set "LARP_ALIAS_CLEAR_UAV=all"
  set "MODES=%MODES% P"
  shift
  goto next
)
if /i "%~1"=="I" (
  set "LARP_FG_SPIN_TAIL_US=1500"
  set "MODES=%MODES% I"
  shift
  goto next
)
if /i "%~1"=="B" (
  rem Dengan fade ghost/gerak cepat FG (default mati sejak 24-12: user memilih tanpa fade), untuk pembanding.
  set "LARP_FG_FAST_FADE=1"
  set "MODES=%MODES% B"
  shift
  goto next
)
if /i "%~1"=="T" (
  set "LARP_PHOTO_TRACE=1"
  set "LARP_PHOTO_TRACE_DIR=%~dp0..\VIllow-data\villow\logs\photo"
  set "MODES=%MODES% T"
  shift
  goto next
)
if /i "%~1"=="A" (
  set "LARP_ALIAS_STRICT=1"
  set "MODES=%MODES% A"
  shift
  goto next
)
if /i "%~1"=="N" (
  set "LARP_ALIAS_SHARE=0"
  set "MODES=%MODES% N"
  shift
  goto next
)
if /i "%~1"=="U" (
  set "LARP_UPLOAD_SINGLEFLIGHT=1"
  set "MODES=%MODES% U"
  shift
  goto next
)
if /i "%~1"=="R" (
  set "LARP_ITEM_COPY_BARRIER=1"
  set "MODES=%MODES% R"
  shift
  goto next
)
echo Huruf tidak dikenal: %~1. Pakai F, S, P, I, B, T, A, N, U dan/atau R. 1>&2
exit /b 2

:run
if not defined MODES (
  echo Pakai: play-uji.bat F S P I B T A N U R  ^(satu atau lebih huruf^) 1>&2
  exit /b 2
)
title VIllow uji:%MODES%
echo Mode uji:%MODES%
call "%~dp0play.bat"
exit /b %errorlevel%
