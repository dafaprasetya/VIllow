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
echo Huruf tidak dikenal: %~1. Pakai F, S, P, I dan/atau B. 1>&2
exit /b 2

:run
if not defined MODES (
  echo Pakai: play-uji.bat F S P I B  ^(satu atau lebih huruf^) 1>&2
  exit /b 2
)
title VIllow uji:%MODES%
echo Mode uji:%MODES%
call "%~dp0play.bat"
exit /b %errorlevel%
