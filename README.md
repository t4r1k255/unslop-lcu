# unslop-lcu

Windows için **sıfır WebView2 / Electron / AI / reklam şişkinliği** ile tek `.exe` (`~6.6 MB`) olarak çalışan, **Vanguard-uyumlu** ultra hafif Native Rust League of Legends LCU istemcisi.

## Arayüzsüz MCP köprüsü

`unslop-bridge.exe` isteğe bağlı, ayrı bir stdio sunucusudur. Grafik arayüzü başlatmaz, dinleme portu açmaz ve arka planda sorgulama yapmaz. MCP istemcisi her çağrıyı standart girdiden tek satır JSON-RPC olarak gönderir. Standart girdi kapandığında köprü çıkar.

- `--game-only` yalnızca `game_stats` aracını sunar. [Riot Live Client Data API](https://developer.riotgames.com/docs/lol#game-client-api) üzerinden yerel oyunun modunu, süresini ve haritasını okur. LCU dosyasını aramaz. Oyun verisi yoksa araç hata döndürür.
- Parametresiz kullanım ayrıca `lcu_status`, `gameflow_phase` ve `aram_cards` araçlarını açar. Bunlar yerel League istemcisine bağlıdır. `--lockfile <yol>` verilirse yalnız o dosya kullanılır. Tüm araçlar parametresiz ve salt okunurdur.
- Köprü Riot istemcisini kapatmaz, sıraya girmez ve maç başlatmaz. Köprü belleği ile LeagueClient belleği ayrı ölçülmelidir. [Araştırma ve ölçüm planı](LCU-ARASTIRMA.md)

Windows PowerShell ile derleme

```powershell
$env:RUSTFLAGS = '-C target-feature=+crt-static'
cargo build --locked --release --target x86_64-pc-windows-msvc -p unslop-lcu --bin unslop-bridge
```

`mcpServers` destekleyen bir istemci için örnek yapılandırma. `command` alanına derlenen dosyanın tam yolunu yazın.

```json
{
  "mcpServers": {
    "unslop": {
      "command": "C:/unslop/target/x86_64-pc-windows-msvc/release/unslop-bridge.exe",
      "args": ["--game-only"]
    }
  }
}
```

## Öne Çıkan Özellikler
- **Çevrimiçi arkadaşlar** — Lobide ve maç ararken başlıktaki sayılar çevrimiçi ve toplam arkadaş sayısını gösterir. Mobil ve meşgul kişiler de listelenir. Durum değişiklikleri geldiğinde liste yenilenir. Paneldeki **Yenile** yalnızca arkadaşları günceller. Son güncelleme başarısız olursa önceki liste uyarıyla korunur. Bağlantı kesilince liste temizlenir.
- **Saf Native Arayüz:** `eframe` + `glow` (OpenGL 2D), reaktif çizim (boştayken `%0.0` CPU, hedef `~15–22 MB` RAM).
- **Vanguard Güvenli:** Sıfır `OpenProcess`, bellek okuma veya DLL enjeksiyonu; yalnızca dosya sistemi tabanlı `lockfile` keşfi ve resmi yerel LCU API (`127.0.0.1` HTTPS + WAMP WebSocket).
- **Arayüz durumu:** Giriş ve yama kontrollerinden sonra `POST /riotclient/kill-ux` isteği gönderilir. Üst çubuk `/riotclient/ux-state` yanıtını gösterir. `Quit` yanıtı RAM tasarrufunu veya Chromium işlemlerinin sonlandığını doğrulamaz. Mağaza ve ganimet için orijinal arayüz tekrar açılabilir.
- **Canlı oyun modları:** `/lol-game-queues/v1/queues` üzerinden etkin, görünür eşleştirme kuyrukları haritaya göre listelenir. Özel oyunlar ayrı bir akış gerektirir. Swiftplay yuvaları orijinal istemcide ayarlanır. **Yenile** düğmesi kuyrukları ve UX durumunu tekrar okur.
- **Maç yanıtı:** Kabul ve ret öncesinde mevcut karar tekrar okunur. Yalnızca devam eden ve henüz yanıtlanmamış kontrollerde istek gönderilir.
- **Maç arama süresi** — Geçen süre ve tahmin `/lol-matchmaking/v1/search` üzerinden alınır. Tahmin bilinmiyorsa `—` gösterilir. Kuyruk olayları kesilirse üç saniyede bir yalnızca arama sırasında durum okunur.
- **Oto UX Kapat** — Maç bulunduğunda ve şampiyon seçimine geçildiğinde ilk kapatma denemesini 320 ms sonrasına planlar. Kabul etmek süreyi yeniden başlatmaz. Riot'un yeniden açma zamanlarına göre `BAN_PICK` başlangıcından 5,32 saniye ve `FINALIZATION` başlangıcından 20,32 saniye sonra ilgili aşama hâlâ sürüyorsa birer kapatma denemesi daha planlanır. Giriş ve yama durumu her seferinde kontrol edilir. Mağazayı elle açmak veya otomatik kapatmayı kapatmak bekleyen istekleri iptal eder. LCU `Quit` bildirirken yükleme penceresi görünebilir.
- **Windows pencere kontrolü** — Oto UX Kapat etkinken maç onayı ve şampiyon seçimi sırasında Unslop mevcut ekran güncellemelerinde [League arayüzünün pencere sınıfını ve başlığını](https://github.com/StuckInLimbo/OBS-ReplayBuffer-Setup/blob/master/Twitch.json) birlikte arar (`RCLIENT`, `League of Legends`). Eşleşen görünür pencereyi küçültmeyi dener. Pencere adı veya sınıfı değişirse işlem yapmaz. Bu yöntem açılışı engellemez ve bellek boşaltmaz. Mağazayı veya orijinal istemciyi Unslop üzerinden elle açmak bu kontrolü durdurur.
- **ARAM kartları** — Oto UX Kapat açıkken kart seçimi sırasında Unslop diğer pencerelerin üstünde kalır. Kart seçimi bittiğinde veya orijinal istemciyi elle açınca normal pencere sırasına döner. UX Kapat düğmesi veya otomatik kapatmayı yeniden etkinleştirmek elle açma istisnasını kaldırır.
- **Şampiyonlar ve ARAM** — Adlar yerel oyun kataloğundan okunur. ARAM ve Mayhem’de ilk seçim sırasında LCU’nun sunduğu iki veya üç kart gösterilir. Kartlar gelmezse **Orijinal istemciyi aç** kullanılabilir. Seçimden sonra atanan şampiyon ve yedekler görünür. **Rünler** bölümü kapalı başlar ve yalnızca oynanan şampiyonun kayıtlı şablonlarını listeler. Serbest seçim listesi ve ikon atlası bu modlarda yüklenmez. Tıklama sonrasında güncel oturum yeniden kontrol edilir. Takım arkadaşıyla takas ayrı bir istektir. Son kararı LCU verir. Eklenen şampiyonların koridor ve kostüm verileri sınırlıdır.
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

Riot istemcisine geçmeden sentetik LCU ile çalışmak için `--mock-lockfile` kullanın. Tasarım ve Windows komutları [yerel servis notlarında](LCU-YEREL-SERVIS.md).
```bash
# Terminal 1
cargo run --release -p mock-lcu -- --lockfile /tmp/unslop-mock.lockfile

# Terminal 2
cargo run --release -p unslop-ui -- --mock-lockfile /tmp/unslop-mock.lockfile
```
Canlı istemci yönü, Riot Client açık oturumu ve EUW aşamaları: [CANLI-ISTEMCI-PLANI.md](./CANLI-ISTEMCI-PLANI.md).

Detaylı mimari ve devir notları için [HANDOFF.md](./HANDOFF.md) ve [AGENTS.md](./AGENTS.md) dosyalarına bakın.
