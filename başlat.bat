@echo off
chcp 65001 >nul
setlocal enabledelayedexpansion
cd /d "%~dp0"

set "ROA_LANG=tr"
set "RETRY_COUNT=0"
if /i "%~1"=="--retry" (
    if not "%~2"=="" set "RETRY_COUNT=%~2"
)

echo ==================================================
echo   rust-optimization-anything (roa) - Osman ARIK
echo ==================================================
echo.

set "ROA_BIN="
if exist "%~dp0roa.exe" (
    set "ROA_BIN=%~dp0roa.exe"
    echo [HAZIR] Paket icindeki roa.exe bulundu. Derleyici gerekmiyor.
) else if exist "%~dp0target\release\roa.exe" (
    set "ROA_BIN=%~dp0target\release\roa.exe"
    echo [HAZIR] Onceden derlenmis target\release\roa.exe bulundu.
) else (
    call :build_from_source
    if errorlevel 1 exit /b 1
    set "ROA_BIN=%~dp0target\release\roa.exe"
)

echo.
:pick_dir
set "TARGET_DIR="
if /i "%ROA_LANG%"=="tr" (
    set /p "TARGET_DIR=Rust proje klasorunu surukle/yapistir (bos birak = cik): "
) else (
    set /p "TARGET_DIR=Drag/paste a Rust project folder (empty = exit): "
)
if "%TARGET_DIR%"=="" exit /b 0
set "TARGET_DIR=%TARGET_DIR:"=%"
if not exist "%TARGET_DIR%" (
    if /i "%ROA_LANG%"=="tr" (
        echo [HATA] Klasor bulunamadi: %TARGET_DIR%
    ) else (
        echo [ERROR] Folder not found: %TARGET_DIR%
    )
    echo.
    goto pick_dir
)

:menu
echo.
echo ==================================================
if /i "%ROA_LANG%"=="tr" (
    echo   Hedef Proje: %TARGET_DIR%  [Dil: TR]
    echo ==================================================
    echo   1. Tara - Ozet + ilk 25 (scan)           [derleyici gerekmez]
    echo   2. Sadece kritik/HIGH tara                [derleyici gerekmez]
    echo   3. Tam Markdown raporu kaydet (roa-rapor.md)
    echo   4. Platform uyumlulugu tara (Win/Lin/Mac) [derleyici gerekmez]
    echo   5. Ortam kontrolu (doctor)                [derleyici gerekmez]
    echo   6. Olcum + otomatik yedek al (baseline)
    echo   7. Dogrula + hata olursa geri al (gate --auto-rollback)
    echo   8. Manuel yedek al (snapshot)             [derleyici gerekmez]
    echo   9. Son yedege geri don (rollback)         [derleyici gerekmez]
    echo   10. Yedekleri listele (rollback --list)
    echo   11. Proje klasorunu degistir
    echo   L. Dil degistir (TR / EN)
    echo   0. Cikis
) else (
    echo   Target Project: %TARGET_DIR%  [Lang: EN]
    echo ==================================================
    echo   1. Scan - Summary + top 25 (scan)         [no compiler]
    echo   2. Scan HIGH severity only                [no compiler]
    echo   3. Save full Markdown report (roa-rapor.md)
    echo   4. Portability scan (Win/Lin/Mac)         [no compiler]
    echo   5. Environment check (doctor)             [no compiler]
    echo   6. Baseline + auto snapshot (baseline)
    echo   7. Verify + auto-rollback (gate --auto-rollback)
    echo   8. Manual snapshot (snapshot)             [no compiler]
    echo   9. Rollback to latest snapshot            [no compiler]
    echo   10. List snapshots (rollback --list)
    echo   11. Change project folder
    echo   L. Switch language (TR / EN)
    echo   0. Exit
)
echo.
set "CHOICE="
if /i "%ROA_LANG%"=="tr" (
    set /p "CHOICE=Secimin (0-11 / L): "
) else (
    set /p "CHOICE=Choice (0-11 / L): "
)

if "%CHOICE%"=="0" exit /b 0
if "%CHOICE%"=="11" goto pick_dir
if /i "%CHOICE%"=="L" (
    if /i "%ROA_LANG%"=="tr" (
        set "ROA_LANG=en"
    ) else (
        set "ROA_LANG=tr"
    )
    goto menu
)
echo.
if "%CHOICE%"=="1" (
    "%ROA_BIN%" --lang %ROA_LANG% scan "%TARGET_DIR%"
) else if "%CHOICE%"=="2" (
    "%ROA_BIN%" --lang %ROA_LANG% scan "%TARGET_DIR%" --min-severity high
) else if "%CHOICE%"=="3" (
    "%ROA_BIN%" --lang %ROA_LANG% scan "%TARGET_DIR%" --out "%TARGET_DIR%\roa-rapor.md"
) else if "%CHOICE%"=="4" (
    "%ROA_BIN%" --lang %ROA_LANG% portability "%TARGET_DIR%"
) else if "%CHOICE%"=="5" (
    "%ROA_BIN%" --lang %ROA_LANG% doctor
) else if "%CHOICE%"=="6" (
    "%ROA_BIN%" --lang %ROA_LANG% baseline "%TARGET_DIR%"
) else if "%CHOICE%"=="7" (
    "%ROA_BIN%" --lang %ROA_LANG% gate "%TARGET_DIR%" --auto-rollback
) else if "%CHOICE%"=="8" (
    set "SNAP_LABEL=manual"
    if /i "%ROA_LANG%"=="tr" (
        set /p "SNAP_LABEL=Yedek etiketi (varsayilan manual): "
    ) else (
        set /p "SNAP_LABEL=Snapshot label (default manual): "
    )
    if "!SNAP_LABEL!"=="" set "SNAP_LABEL=manual"
    "%ROA_BIN%" --lang %ROA_LANG% snapshot "%TARGET_DIR%" --label "!SNAP_LABEL!"
) else if "%CHOICE%"=="9" (
    "%ROA_BIN%" --lang %ROA_LANG% rollback "%TARGET_DIR%"
) else if "%CHOICE%"=="10" (
    "%ROA_BIN%" --lang %ROA_LANG% rollback "%TARGET_DIR%" --list
) else (
    if /i "%ROA_LANG%"=="tr" (
        echo [UYARI] Gecersiz secim.
    ) else (
        echo [WARN] Invalid choice.
    )
)
echo.
pause
goto menu

:build_from_source
where rustup >nul 2>&1
if errorlevel 1 (
    echo [HATA] roa.exe bulunamadi ve rustup kurulu degil.
    echo Hazir roa.exe surumunu GitHub Releases sayfasindan indirin:
    echo https://github.com/osman-ARIK/rust-optimization-anything/releases
    pause
    exit /b 1
)

echo [1/2] stable-x86_64-pc-windows-gnu toolchain kontrol ediliyor...
rustup toolchain list | findstr /i "stable-x86_64-pc-windows-gnu" >nul
if errorlevel 1 (
    echo Toolchain kurulu degil, yukleniyor...
    rustup toolchain install --no-self-update stable-x86_64-pc-windows-gnu
    if errorlevel 1 (
        echo [HATA] Toolchain kurulumu basarisiz oldu.
        pause
        exit /b 1
    )
) else (
    echo Toolchain zaten kurulu.
)

echo.
echo [2/2] roa.exe release modda derleniyor...
cargo +stable-x86_64-pc-windows-gnu build --release
if errorlevel 1 (
    if %RETRY_COUNT% LSS 2 (
        set /a NEXT_RETRY=%RETRY_COUNT%+1
        echo.
        echo [UYARI] Derleme hatasi algilandi. 2 saniye sonra otomatik yeniden baslatiliyor... ^(Deneme !NEXT_RETRY!/2^)
        timeout /t 2 /nobreak >nul
        start "" "%~f0" --retry !NEXT_RETRY!
        exit /b 1
    )
    echo [HATA] Derleme %RETRY_COUNT% yeniden denemeden sonra da basarisiz oldu.
    pause
    exit /b 1
)

echo.
echo [TAMAM] Derleme basarili.
exit /b 0
