# unslop-lcu

Windows için **sıfır WebView2 / Electron / AI / reklam şişkinliği** ile tek `.exe` (`~6.6 MB`) olarak çalışan, **Vanguard-uyumlu** ultra hafif Native Rust League of Legends LCU istemcisi.

## Öne Çıkan Özellikler
- **Saf Native Arayüz:** `eframe` + `glow` (OpenGL 2D), reaktif çizim (boştayken `%0.0` CPU, hedef `~15–25 MB` RAM).
- **Vanguard Güvenli:** Sıfır `OpenProcess`, bellek okuma veya DLL enjeksiyonu; yalnızca dosya sistemi tabanlı `lockfile` keşfi ve resmi yerel LCU API (`127.0.0.1` HTTPS + WAMP WebSocket).
- **1+ GB RAM Tasarrufu:** Oturum ve yama tamamlandığında `POST /riotclient/kill-ux` ile Chromium arayüzünü (`LeagueClientUxRender.exe`) kapatır; mağaza/ganimet gerektiğinde tek tuşla `POST /riotclient/launch-ux` ile açıp kapatır.
- **Hızlı Champ Select & Rünler:** Türkçe katlamalı `<0.1 ms` arama, Hover/Ban/Lock, D/F büyü, resimsiz hızlı kostüm listesi, ARAM bench/takas, mini sohbet, sınırsız `runes.toml` şablonu ve tekil `[Unslop]` rün sayfası senkronu (`PUT` + `DELETE`/`POST` fallback).
- **Deterministik API Pacing:** `LeagueClient.exe`'yi 0 ms istek yağmuruna tutmamak için otomatik/zincirleme LCU isteklerinde sabit `300 ms` (`API_SETTLE_DELAY`) sakinleşme aralığı (rastgele anti-bot gecikmesi yok).
- **Maç İçi Uyku & Güvenli Çıkış:** `InProgress` fazında GPU doku önbelleği boşaltılır (`0 FPS`), `X` çıkışında 3 seçenekli koruma penceresi açılır ve aktif maçta `LoL'ü Tamamen Kapat` kilitlenir.

## Windows'ta Hızlı Başlangıç
1. [Releases (`v0.1.0-alpha`)](https://github.com/t4r1k255/unslop-lcu/releases/tag/v0.1.0-alpha) sayfasından `unslop-lcu.exe` dosyasını indir (harici DLL veya Rust kurulumu gerekmez).
2. League of Legends'ı açıp lobiye kadar giriş yap.
3. `unslop-lcu.exe`'yi çalıştır (log almak için PowerShell'de: `$env:RUST_LOG="info"; .\unslop-lcu.exe 2> unslop.log`).

## Antigravity ile Devam Etme (Windows)
```bash
git clone https://github.com/t4r1k255/unslop-lcu.git
```
Klasörü Windows Antigravity'de **Workspace** olarak aç ve yeni sohbette şunu gönder:
> `@HANDOFF.md dosyasını oku; CachyOS'ta geliştirdiğimiz unslop-lcu.exe'yi Windows üzerinde gerçek LeagueClient.exe karşısında canlı test ediyoruz.`

## Yerel Mock LCU Testi (Linux / Windows)
```bash
# Terminal 1
cargo run --release -p mock-lcu -- --lockfile /tmp/unslop-mock.lockfile

# Terminal 2
cargo run --release -p unslop-ui -- --lockfile /tmp/unslop-mock.lockfile
```
Detaylı mimari ve devir notları için [HANDOFF.md](./HANDOFF.md) ve [AGENTS.md](./AGENTS.md) dosyalarına bakın.
