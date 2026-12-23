@echo off
setlocal
cd /d "%~dp0"
rem VIllow release package: a folder (and a zip) users run without building anything.
rem   dist\VIllow-<versi>\VIllow.exe        launcher (Main, Siapkan shader, Pengaturan)
rem   dist\VIllow-<versi>\bin\larp.exe      larp + file runtime (D3D12, fsr, xess, shader-replace, dxil.dll)
rem   README.md, LICENSE, CREDITS.md, CHANGELOG-VILLOW.md, villow.env.example, licenses\ (lisensi file pihak ketiga)
rem Cache, save dan log pengguna dibuat di folder paket itu sendiri (bisa dipindah di Pengaturan > Folder).
rem Jalankan build.bat dulu. Pakai: package.bat [versi]   (default 1.0)

set "VER=%~1"
if "%VER%"=="" set "VER=1.0"
set "SRC=%~dp0target\villow\release"
set "PKG=%~dp0dist\VIllow-%VER%"

if not exist "%SRC%\larp.exe" (
  echo Belum ada build: jalankan build.bat dulu. 1>&2
  goto fail
)
if not exist "%SRC%\D3D12\D3D12Core.dll" (
  echo File runtime belum ada di %SRC%: jalankan build.bat dengan folder paket Larp-Navi. 1>&2
  goto fail
)

if exist "%PKG%" rmdir /s /q "%PKG%"
mkdir "%PKG%\bin"

echo Launcher ...
rem Launcher dibangun dari launcher\ (build-launcher.bat); gambar dari launcher\assets\ bila ada.
if exist "%~dp0launcher\build-launcher.bat" (
  rem Paket rilis publik: tanpa artwork resmi (background.png, logo-gta6.png tidak ada di git).
  set "VILLOW_NO_ARTWORK=1"
  call "%~dp0launcher\build-launcher.bat" "%PKG%"
  if errorlevel 1 (
    echo Launcher gagal dikompilasi. 1>&2
    goto fail
  )
) else if exist "%~dp0VIllow.exe" (
  copy /Y "%~dp0VIllow.exe" "%PKG%\" >nul
) else (
  echo PERINGATAN: tidak ada launcher\build-launcher.bat maupun VIllow.exe; paket dibuat tanpa launcher. 1>&2
)

echo larp dan file runtime ...
copy /Y "%SRC%\larp.exe" "%PKG%\bin\" >nul
for %%F in (dxil.dll msvcp140.dll) do if exist "%SRC%\%%F" copy /Y "%SRC%\%%F" "%PKG%\bin\" >nul
for %%D in (D3D12 fsr xess shader-replace) do if exist "%SRC%\%%D" xcopy /E /I /Q /Y "%SRC%\%%D" "%PKG%\bin\%%D" >nul

echo Dokumen dan lisensi ...
for %%F in (README.md LICENSE CREDITS.md CHANGELOG-VILLOW.md) do copy /Y "%~dp0%%F" "%PKG%\" >nul
rem Contoh config: salin menjadi villow.env di samping VIllow.exe untuk setelan tetap (dibaca otomatis).
if exist "%~dp0launcher\villow.env.example" copy /Y "%~dp0launcher\villow.env.example" "%PKG%\villow.env.example" >nul
set "RUNTIME="
if exist "%~dp0runtime-dir.txt" set /p RUNTIME=<"%~dp0runtime-dir.txt"
if not defined RUNTIME set "RUNTIME=%~dp0..\Larp-Navi\Larp-Navi-v16.7-RDNA1"
if exist "%RUNTIME%\licenses" xcopy /E /I /Q /Y "%RUNTIME%\licenses" "%PKG%\licenses" >nul
if exist "%RUNTIME%\THIRD-PARTY-NOTICES.txt" copy /Y "%RUNTIME%\THIRD-PARTY-NOTICES.txt" "%PKG%\" >nul

echo Zip ...
if exist "%~dp0dist\VIllow-%VER%.zip" del "%~dp0dist\VIllow-%VER%.zip"
powershell -NoProfile -Command "Compress-Archive -Path '%PKG%\*' -DestinationPath '%~dp0dist\VIllow-%VER%.zip' -CompressionLevel Optimal"
if errorlevel 1 (
  echo Zip gagal, folder paket tetap ada: %PKG% 1>&2
  goto fail
)
powershell -NoProfile -Command "(Get-FileHash '%~dp0dist\VIllow-%VER%.zip' -Algorithm SHA256).Hash.ToLower() + '  VIllow-%VER%.zip' | Set-Content -Encoding ascii '%~dp0dist\SHA256SUMS.txt'"

echo.
echo Selesai:
echo   %PKG%
echo   %~dp0dist\VIllow-%VER%.zip  (+ dist\SHA256SUMS.txt)
exit /b 0

:fail
pause
exit /b 1
