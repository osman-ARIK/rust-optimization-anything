# rust-optimization-anything (`roa`)

[English](./README.md) | **Türkçe**

Mevcut Rust projelerini güvenli şekilde optimize etmek ve Windows / Linux / macOS arasında çalıştırılabilir hale getirmek için **%100 saf Rust, sıfır harici bağımlılıklı, çoklu platform** CLI aracı, MCP sunucusu ve AI kodlama eklentisi.

WSL, `fork()` veya POSIX kabuk varsayımı yoktur. Dahili **Türkçe ve İngilizce (`--lang tr|en`)** dil desteği içerir.

## Kimler İçin?

1. **Rust geliştiricileri ve yapay zeka ile kod yazdıranlar:** `baseline → optimize → gate/rollback` güvenlik ağı ile daha hızlı ve küçük Rust uygulamaları üretmek isteyenler.
2. **Başka bir işletim sisteminde yazılmış Rust projesini kendi makinesinde çalıştırmak isteyenler:** `roa doctor` eksik linker/derleyici sorunlarını gösterir, `roa portability` Windows/Linux/macOS uyumluluk engellerini bulur.

## AI Agent ile Tek Seferde Kurulum

Bu repo bağlantısını **Antigravity, Claude Code, Cursor veya Codex** içine yapıştırıp şunu söylemen yeterli:

> *"https://github.com/osman-ARIK/rust-optimization-anything bağlantısındaki eklentiyi kendine kur."*

Agent kurulum adımları:
1. Windows'ta `./install.ps1`, Linux/macOS'ta `sh ./install.sh` çalıştır (derleyici olmadan doğrudan GitHub Releases'ten hazır binary'yi indirir).
2. [`mcp_config.json`](./mcp_config.json) / [`.mcp.json`](./.mcp.json) dosyasındaki MCP sunucusunu ekle (`command: "roa"`, `args: ["mcp"]`).
3. [`skills/rust-optimization-anything/SKILL.md`](./skills/rust-optimization-anything/SKILL.md) dosyasını yükle (Antigravity'de doğrudan [`plugin.json`](./plugin.json) eklentisi olarak kullanılabilir).
4. `roa --lang tr doctor` (veya MCP `roa_doctor`) ile doğrula.

## Hızlı Başlangıç (Derleyici Gerekmez)

İşletim sistemine uygun hazır paketi [GitHub Releases](https://github.com/osman-ARIK/rust-optimization-anything/releases) sayfasından indir:
- **Windows:** `roa-windows-x86_64.zip` dosyasını çıkar ve **`başlat.bat`** dosyasına çift tıkla (TR/EN menülü; `scan`, `portability`, `snapshot`, `rollback` ve `doctor` için Rust/GCC/Visual Studio gerekmez).
- **Linux:** `roa-linux-x86_64.tar.gz` çıkar ve `./roa --lang tr scan .` çalıştır.
- **macOS (Apple Silicon):** `roa-macos-aarch64.tar.gz` çıkar ve `./roa --lang tr scan .` çalıştır.

## Özellikler

- **Ortam Tanı (`roa doctor`):** OS/mimari, `cargo`, `rustc`, `clippy`, linker (`link.exe`, `gcc`/`cc`, `clang`) ve `git` kontrolü + eksik araçlar için çözüm ipucu.
- **Optimizasyon Taraması (`roa scan`):** Döngü içi klon (`ALLOC-001`), `.to_string()`/`.to_owned()` (`STR-001`), `format!` (`ALLOC-003`), `with_capacity` eksikliği (`ALLOC-002`), mutex kilidi (`LOCK-001`), önbelleksiz `Regex::new` (`COLL-001`), `O(n)` koleksiyon işlemleri (`COLL-002`/`COLL-003`), tamponsuz dosya I/O (`IO-002`) ve `Cargo.toml` `[profile.release]` ayarları (`CARGO-001..005`). `Arc::clone`/`Rc::clone` atlanır, muhtemel ucuz handle klonları `LOW` olarak düşürülür.
- **Platform Uyumluluğu (`roa portability`):** Korumasız Unix/Windows API'leri (`PORT-001`/`PORT-002`), sabit `sh`/`bash`/`cmd`/`powershell` çağrıları (`PORT-003`), sabit OS dosya yolları (`PORT-004`), fallback'siz `HOME`/`USERPROFILE` (`PORT-005`), platforma özel bağımlılıklar (`PORT-006`) ve `openssl`/`openssl-sys` linker riskleri (`PORT-007`).
- **Ölçüm, Kapı ve Geri Alma (`baseline`, `gate --auto-rollback`, `snapshot`, `rollback`):** Git olmasa bile yedek alır, test/boyut/hız karşılaştırır, sorun çıkarsa otomatik veya manuel geri döner (`pre-rollback` güvenlik yedeği dahil).

## CLI Örnekleri

```sh
# Dil seçimi (veya ROA_LANG=tr ortam değişkeni)
roa --lang tr doctor
roa --lang en scan .

# Tarama (varsayılan: ilk 25 + en sıcak dosyalar + toplam özet)
roa --lang tr scan .
roa --lang tr scan . --min-severity high --top 20
roa --lang tr scan . --all
roa --lang tr scan . --out roa-rapor.md

# Platform uyumluluğu taraması
roa --lang tr portability .
roa --lang tr portability . --out portability-report.md

# Ölçüm + otomatik yedek alma
roa --lang tr baseline .

# Doğrulama + hata olursa otomatik geri alma
roa --lang tr gate . --auto-rollback

# Manuel yedekleme ve geri alma
roa --lang tr snapshot . --label degisiklik-oncesi
roa --lang tr rollback . --list
roa --lang tr rollback .
```

## MCP Araçları (8)

| Araç | Açıklama | Derleyici Gerekir mi? |
| --- | --- | :---: |
| `roa_doctor` | OS, mimari, `cargo`, `rustc`, `clippy`, linker ve `git` kontrolü | Hayır |
| `roa_scan` | `.rs` ve `Cargo.toml` taraması (`min_severity`, `top` destekli) | Hayır |
| `roa_portability` | Windows/Linux/macOS uyumluluk engellerini bulur (`PORT-001`..`PORT-007`) | Hayır |
| `roa_profile_suggest` | `[profile.release]` iyileştirme önerisi üretir | Hayır |
| `roa_snapshot` | `Cargo.toml`, `Cargo.lock` ve `.rs` dosyalarını yedekler | Hayır |
| `roa_rollback` | Yedekleri listeler veya geri yükler (`pre-rollback` güvenlik yedeğiyle) | Hayır |
| `roa_baseline` | Test, derleme süresi, binary boyutu ve benchmark ölçümü kaydeder | Evet (`cargo`) |
| `roa_gate` | Değişiklikleri baseline ile doğrular (`auto_rollback` destekli) | Evet (`cargo`) |

## Lisans

[MIT Lisansı](./LICENSE) — Telif Hakkı (c) 2026 **Osman ARIK** ([osman-ARIK](https://github.com/osman-ARIK)). Kişisel ve ticari kullanıma serbesttir; isim/telif atfı korunmalıdır.
