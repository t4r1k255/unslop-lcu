# Unslop LCU — Cross-OS Devir & Windows Canlı Test Rehberi (`HANDOFF.md`)

20 Aralık güncellemesi · [Çekirdek RAM analizi](RAM-ANALIZI.md) ve [kostüm ile maç sonu regresyonları](REGRESYONLAR.md) ayrı izleniyor.

> Windows Antigravity oturumunda bu klasörü Workspace olarak açıp yeni sohbete şunu yapıştırman yeterli:
> `@HANDOFF.md dosyasını oku; CachyOS'ta geliştirdiğimiz unslop-lcu.exe'yi Windows üzerinde gerçek LeagueClient.exe karşısında canlı test ediyoruz.`

---

## 1. Mevcut Durum Özeti
- **Windows yerel doğrulama** — 5 crate'li modular workspace, **41 / 41 birim + uçtan uca TLS/WAMP testi** geçiyor (`crates/unslop-lcu/tests/e2e_lifecycle.rs` dahil).
- **Standalone Windows binary hazır:** `target/x86_64-pc-windows-gnu/release/unslop-lcu.exe` (**`6.6 MB`**, `IMAGE_SUBSYSTEM_WINDOWS_GUI`, sıfır harici DLL — GitHub Releases `v0.1.0-alpha` altında ekli).
- **Sıradaki adım:** Windows'ta gerçek `LeagueClient.exe` karşısında canlı doğrulama (RAM/CPU ölçümü, `kill-ux`/`launch-ux` davranışı, DPI ölçekleme, Champ Select rün/büyü/kostüm senkronu ve maç sonu skor akışı).
- **21 Aralık yönü:** `LeagueClient.exe` olmadan ARAM için Riot Client açık oturumunu kullanan hafif servis planı: [CANLI-ISTEMCI-PLANI.md](CANLI-ISTEMCI-PLANI.md).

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
1. **Lobi ve bellek ölçümü** — Aynı lobide, aynı pencere boyutunda Görev Yöneticisi’ndeki tüm League satırlarını ve Unslop’u ayrı kaydet. Orijinal arayüz açıkken ve kapatma isteğinden 30 saniye sonra karşılaştır. `Quit` yanıtı bir bellek ölçümü değildir. Unslop için 15–22 MB hedeftir.
2. **Mod ve UX kontrolü** — **Yenile** ile listeyi güncelle. ARAM ve etkinse ARAM Mayhem ayrı görünmeli. **Mağaza/Ganimet Aç** sonrasında pencere kullanıcı kapatana kadar açık kalmalı. **UX Kapat** sonrası ve maç bulunduğunda üst çubuktaki LCU yanıtını ve gerçek pencere durumunu ayrı kaydet. İkon atlası yalnızca serbest şampiyon seçimi olan ekranlarda yüklenir. ARAM ve Mayhem’de arama, rol filtreleri ve seçim ızgarası görünmemeli.
3. **Arama ve şampiyon seçimi** — Geçen sürenin ilerlediğini kontrol et. Tahmin yoksa çizgi görünmeli. İlk seçimde `/lol-lobby-team-builder/champ-select/v1/subset-champion-list` ve gerekirse `/lol-champ-select/v1/pickable-champion-ids` üzerinden gelen 2–3 kartın orijinal istemciyle eşleştiğini kontrol et. Yerel seçim eylemi aktifken bir karta tıklayınca seçimin iki pencerede de göründüğünü doğrula. Canlı doğrulama tamamlanana kadar gerekirse **Oto UX Kapat** seçeneğini devre dışı bırak. ARAM yedeklerinden birini seçtikten sonra takım satırı ve seçili şampiyon değişmeli. Aynı yedeğe ikinci tıklama eski kimliği kullanmamalı. Takım arkadaşıyla takas yolu `/lol-champ-select/v1/session/champion-swaps/{id}/request`.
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
- **Windows yerel derleme (PowerShell, MSVC):** `$env:RUSTFLAGS="-C target-feature=+crt-static"; cargo build --target x86_64-pc-windows-msvc --release --locked -p unslop-ui`. Çıktı `target/x86_64-pc-windows-msvc/release/unslop-lcu.exe`.
- **Salt okunur canlı kontrol** — `cargo test --workspace --locked --test live_readonly -- --ignored --nocapture` yalnızca UX durumunu ve kuyrukları okur. `MinimizeAll` küçültme isteğini belirtir.
- **Tam test paketi:** `cargo test --workspace --offline`
