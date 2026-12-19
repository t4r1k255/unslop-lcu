# Unslop LCU — Cross-OS Devir & Windows Canlı Test Rehberi (`HANDOFF.md`)

> Windows Antigravity oturumunda bu klasörü Workspace olarak açıp yeni sohbete şunu yapıştırman yeterli:
> `@HANDOFF.md dosyasını oku; CachyOS'ta geliştirdiğimiz unslop-lcu.exe'yi Windows üzerinde gerçek LeagueClient.exe karşısında canlı test ediyoruz.`

---

## 1. Mevcut Durum Özeti
- **CachyOS geliştirme & doğrulama tamamlandı:** 5 crate'li modular workspace, **32 / 32 birim + uçtan uca TLS/WAMP testi** geçiyor (`crates/unslop-lcu/tests/e2e_lifecycle.rs` dahil).
- **Standalone Windows binary hazır:** `target/x86_64-pc-windows-gnu/release/unslop-lcu.exe` (**`6.6 MB`**, `IMAGE_SUBSYSTEM_WINDOWS_GUI`, sıfır harici DLL — GitHub Releases `v0.1.0-alpha` altında ekli).
- **Sıradaki adım:** Windows'ta gerçek `LeagueClient.exe` karşısında canlı doğrulama (RAM/CPU ölçümü, `kill-ux`/`launch-ux` davranışı, DPI ölçekleme, Champ Select rün/büyü/kostüm senkronu ve maç sonu skor akışı).

---

## 2. Kilitlenen Mimari Kararlar (`/grill-me` Özeti)
| Konu | Karar |
| :--- | :--- |
| **UI & Render** | Saf native Rust `eframe 0.31` (`default-features = false`, **`glow` OpenGL 2D** backend). Sıfır `wgpu`, WebView2, Tauri, Electron, `tokio`, `reqwest`, `hyper` veya `sysinfo`. |
| **Reaktif Uyku** | Koşulsuz `ctx.request_repaint()` yasak; yalnızca kullanıcı girdisi veya WAMP WebSocket olayında tek kare çizim. 1 Hz sayaç sadece `ReadyCheck` / `ChampSelect` fazında aktif (`%0.0` boşta CPU). |
| **Vanguard Güvenliği** | Sıfır `OpenProcess`, bellek okuma, DLL enjeksiyonu veya süreç komut satırı tarama. `lockfile` keşfi %100 dosya sistemi üzerinden: `--lockfile` → `%PROGRAMDATA%\Riot Games\Metadata\league_of_legends.live\league_of_legends.live.product_settings.yaml` → `%PROGRAMDATA%\Riot Games\RiotClientInstalls.json` → standart disk yolları. |
| **TLS & Ağ** | Yalnızca `127.0.0.1` / `localhost` izinli keep-alive `ureq` + `tungstenite` WAMP 1.0 WebSocket (`[5,"OnJsonApiEvent"]`). |
| **UX Yaşam Döngüsü** | `POST /riotclient/kill-ux` yalnızca `GET /lol-login/v1/session == "SUCCEEDED"` ve yama boştayken çalışır. Kullanıcı **`Mağaza/Ganimet Aç`** (`POST /riotclient/launch-ux`) dediğinde `auto_kill_attempted = true` kalır; kullanıcı tekrar kapatana kadar açtığı mağaza penceresi geri kapatılmaz. `std::panic::set_hook` çökme anında acil `launch-ux` tetikler. |
| **Güvenli Çıkış** | Kapatırken (`X`) 3 seçenekli onay penceresi açılır: `[Orijinal UX'i Aç ve Çık]`, `[LoL'ü Tamamen Kapat]` (`GameStart`/`InProgress`/`Reconnect` fazlarında kilitli), `[UX Kapalı Arkada Bırak]`. |
| **Mikro-Atlas & RAM** | 50+ şampiyon + rün + büyü ikonu tekil `512×512` `RGBA8` (`1.0 MB`) atlas (`atlas.rgba` + `atlas.json` disk önbelleği). GPU yüklemesinden hemen sonra CPU `Vec<u8>` tamponu `drop` edilir. Kostümler metin listesidir. `InProgress` fazında GPU doku handle'ı boşaltılır (`0 FPS`). |
| **Champ Select & Rünler** | Türkçe karakter katlamalı (`ş/ğ/ı/İ/ö/ü/ç`) `<0.1 ms` arama, Hover/Ban/Lock, D/F büyüler, ARAM bench/takas, mini sohbet, 9-slot interaktif rün düzenleyici, sınırsız `runes.toml` şablonu ve tekil düzenlenebilir `[Unslop]` LCU rün sayfası (`PUT` + `DELETE`/`POST` fallback). |
| **Deterministik API Debounce** | `API_SETTLE_DELAY = 300 ms` sabit aralık (`kill-ux`, opsiyonel `Auto-Accept`, Lock-in sonrası `PushRuneTemplate` ve `UpdateMySelection`). `ChampSelectAction` (hover/ban/lock) son saniye kaçırmamak için anlık (`0 ms`) gider; rastgele/anti-bot gecikmesi yoktur. |
| **Auto-Accept** | Varsayılan **KAPALI** (`false`), üst barda isteğe bağlı şalter. |

---

## 3. Proje Yapısı & Ajan Skill Haritası
- `AGENTS.md` — Proje geneli sıfır şişkinlik, Vanguard ve UX güvenlik kuralları (otomatik yüklenir).
- `.agents/skills/`
  - `lcu-protocol-safety/SKILL.md` — Lockfile keşfi, loopback TLS, WAMP, `[Unslop]` rün senkronu ve UX koruyucu.
  - `egui-zero-bloat/SKILL.md` — Reaktif çizim, `512×512` Mikro-Atlas, Türkçe katlamalı arama ve `InProgress` uyku modu.
  - `windows-cross-verify/SKILL.md` — `mock-lcu` testi, `x86_64-pc-windows-gnu` çapraz derleme ve COFF DLL denetimi.
- `crates/`
  - `unslop-proto` — Saf DTO, lockfile ayrıştırıcı, WAMP codec ve `LcuCommand`/`LcuEvent` kanal kontratları.
  - `unslop-lcu` — Dosya tabanlı keşif, TLS REST/WAMP işçileri, `SafetyState`, `API_SETTLE_DELAY` (`300 ms`) ve panic hook.
  - `unslop-data` — Gömülü veri kataloğu, `MicroAtlas`, Türkçe katlamalı arama ve `runes.toml` deposu.
  - `unslop-ui` — Tek `.exe` çıktısı (`unslop-lcu.exe`), `eframe/glow` arayüz ve tüm ekranlar.
  - `mock-lcu` — Yalnızca geliştirme/test amaçlı tek portlu self-signed HTTPS + WAMP LCU simülatörü.

---

## 4. Windows Canlı Test Kontrol Listesi
1. **Lobi & `kill-ux`:** Normal LoL'ü açıp ana lobiye kadar giriş yap. Görev Yöneticisi'nde `LeagueClientUxRender.exe` (~1+ GB) değerini gör. `unslop-lcu.exe`'yi başlat:
   - Otomatik `Bağlı (:port)` olmalı ve 300 ms sonra `kill-ux` ile orijinal Chromium penceresini kapatmalı.
   - Görev Yöneticisi'nde `unslop-lcu.exe` RAM (~15–25 MB) ve boşta CPU (`%0.0`) değerlerini doğrula.
2. **Mağaza / Ganimet Döngüsü:** **`Mağaza/Ganimet Aç`** → orijinal pencerenin açıldığını ve açık kaldığını (geri kapanmadığını), ardından **`UX Kapat (-1 GB)`** ile tekrar kapandığını kontrol et.
3. **Champ Select (Özel Oyun / Antrenman Modu):**
   - Arama kutusunda `kaisa`, `irelia` gibi aramaların anında çalıştığını gör.
   - Kostüm, D/F büyüler ve 9-slot **`LCU'ya Gönder`** (`[Unslop]` sayfası) akışını doğrula.
4. **Maç İçi Uyku & Çıkış Kilidi:** Oyuna girdiğinde (`InProgress`) uyku ekranına geçtiğini ve `X` çıkış penceresinde **`LoL'ü Tamamen Kapat`** seçeneğinin kilitli olduğunu kontrol et.
5. **Log Alma (Sorun Çıkarsa):** Release sürümünde konsol penceresi kapalı (`windows_subsystem = "windows"`) olduğu için PowerShell'den logları dosyaya yönlendirerek çalıştır:
   ```powershell
   $env:RUST_LOG="info"
   .\unslop-lcu.exe --lockfile "C:\Riot Games\League of Legends\lockfile" 2> unslop.log
   ```
   *(Varsayılan keşif otomatik çalışıyorsa `--lockfile` argümanını vermen gerekmez.)*

---

## 5. Derleme Komutları
- **CachyOS → Windows tek `.exe`:** `./scripts/build-windows.sh` (`cargo-zigbuild` + `llvm-dlltool`)
- **Windows yerel derleme (Rust kuruluysa):** `cargo build --release -p unslop-ui`
- **Tam test paketi:** `cargo test --workspace --offline`
