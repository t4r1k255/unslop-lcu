# Unslop — Hafif Canlı İstemci Planı

21 Aralık 2026 · Yerel servis tasarımı ve canlı bağlantı ölçütleri

## Hedef

`LeagueClient.exe` (~1 GiB) çalışmadan, Unslop üzerinden normal ARAM sırasına girmek. Maç kabulünü ve şampiyon seçimini kullanıcı yapar; maç başlayınca resmi oyun açılır. Unslop + yeni servis toplamı en fazla **200 MiB** çalışma kümesi kullanır. Oyun, Vanguard ve tepsideki Riot Client ayrı raporlanır.

## Durum

- **Aşama A (`crates/unslop-service`) tamamlandı:** `Backend` arayüzü, `MockBackend` (Normal ARAM `450` ve ARAM Mayhem `2400`), `instance_id` + artan `revision` + `GET /unslop-service/v1/snapshot`, atomik temp+rename kalıcılık (zamanlayıcı hariç, açılışta komut tekrar oynatılmaz), `unslop-lcu` içinde tamponlu snapshot/revision gerileme kurtarması (`start_service`), `unslop-ui` içinde `--service-lockfile` ve tek-proses `--embedded-service aram|mayhem` desteği eklendi.
- **Kabul testleri geçti:** `crates/unslop-service/tests/acceptance.rs` (4/4): ARAM `450` tam akış, Mayhem `2400` kart doğrulaması, yeniden başlatma kalıcılığı, eski `instance_id` yoksayma ve aynı örnekte `revision` gerilemesinde snapshot resync.
- **RAM minimizasyonu uygulandı (Windows ölçümü bekleniyor):**
  - `unslop-ui` ve `unslop-service` içinde yalnızca kendi sürecine uygulanan Win32 `SetProcessWorkingSetSizeEx(GetCurrentProcess(), usize::MAX, usize::MAX, 0)` bellek kırpma (harici süreç erişimi sıfır).
  - `NativeOptions`: `depth_buffer: 0`, `stencil_buffer: 0`, `multisampling: 0`, `persist_window: false`, `max_texture_side <= 1024`.
  - `InProgress` fazında GPU doku boşaltma + `atlas_uvs` / `chat_messages` `shrink_to_fit()`.
  - Tek-proses `--embedded-service aram|mayhem` modu (ikinci süreç ek yükünü kaldırır).
  - `scripts/Measure-MockRam.ps1` hem `mock-lcu.exe` hem `unslop-service.exe` (`450` ve `2400`) ölçebilecek şekilde genelleştirildi.
- **113,28 MiB** yalnızca eski Unslop + `mock-lcu` sentetik ARAM Mayhem referansıdır; yeni Windows MSVC/GNU ölçümü Windows tarafında yeniden alınmalıdır. **Canlı `LeagueClient.exe`'siz eşleştirme** hâlâ Aşama 0A doğrulamasına bağlıdır.

## Alınan kararlar

| Konu | Karar |
|---|---|
| Unslop ↔ servis protokolü | Mevcut ekranlar, DTO'lar ve LCU uyumlu REST + WebSocket alt kümesi korunur. Bağlantı ve durum katmanı snapshot ve revision desteği kazanır. |
| Servisin dış yüzü | İlk uygulama yerel mock ile çalışır. Canlı veri kaynağı henüz doğrulanmadı. |
| Olay günlüğü | Yok. Yalnızca son durumun tek kopyası + artan `revision`. |
| Kimlik doğrulama | Yerel test kimliği servise aittir. Riot Client'ta açık oturumun yeni servise LoL eşleştirme erişimi sağladığı doğrulanmadı. |
| Bölge / hesap | EUW (EUW1). Yalnızca ayrı test hesabı; ana hesap kullanılmaz. |
| Vanguard / tespit | Kaçma, gizleme, süreç saklama veya anti-cheat atlatma plana dahil edilmez. Tespit garantisi yoktur. |

## Mimari

### Yerel servis

- Yeni crate: `crates/unslop-service` (kütüphane + `unslop-service.exe`).
- `Backend` arayüzü:
  - Komutlar: `create_lobby`, `start_search`, `cancel_search`, `accept_ready_check`, `decline_ready_check`, `pick_card`, `leave_lobby`, `reconnect`.
  - Durum: lobi, sıra/arama, maç bulundu, sunulan ARAM kartları, seçilen/kesinleşen şampiyon, oyun geçişi.
- `MockBackend`: mevcut `mock-lcu` durum makinesi. Tüm yerel testler bununla yapılır.
- `LiveBackend` tasarımı, canlı erişim yöntemi doğrulandıktan sonra belirlenir.
- Unslop yalnızca niyet gönderir; hiçbir geçişi tahmin etmez.

### Yerel protokol

- Mevcut LCU uyumlu uç noktalar korunur.
- Servis her açılışta rastgele bir `instance_id` üretir. Her anlamlı durum değişiminde `revision` artar.
- `GET /unslop-service/v1/snapshot` tam durumu `{ instance_id, revision, state }` biçiminde döndürür. WAMP olayları aynı örnek kimliğini ve revision değerini taşır.
- `crates/unslop-lcu/src/client.rs` önce WAMP'a abone olur, gelen olayları tamponlar ve snapshot alır. Snapshot uygulandıktan sonra aynı `instance_id` değerini taşıyan ve snapshot'tan daha yeni olan olayları revision sırasıyla işler.
- `crates/unslop-ui/src/state.rs` içindeki `apply_event` yeni servis örneğinin snapshot'ını uygulamadan önce eski lobi, sıra, seçim ve kart durumunu temizler. Eski örneğin gecikmiş olaylarını yok sayar.
- Tampondaki eski revision değerleri atılır. Aynı servis örneğinde sıralı akışın revision değerinin geriye gittiği veya yeni snapshot'ın son uygulanandan daha düşük revision taşıdığı doğrulanırsa durum temizlenir ve tam snapshot alınır.
- Servise ait keşif dosyasının biçimi `unslop-service:<pid>:<port>:<token>:https` olarak tasarlanır. UI yalnızca kendi yerel test servisi olarak doğruladığı kaynağa bağlanır.

### Kalıcılık

- Anlamlı geçişlerde (faz değişimi, kabul, kart seçimi, kesinleşen şampiyon) atomik yazma: geçici dosya + rename.
- Zamanlayıcı değerleri yazılmaz.
- Yeniden açılışta hiçbir komut tekrar oynatılmaz (oto-kabul / oto-seçim yok).
- `MockBackend` son durumdan sürer; `LiveBackend` için otorite Riot sunucusudur, dosya yalnızca son bilinen durumdur.

## A. Yerel doğrulama (mock ile)

| Senaryo | Kuyruk | Kapsam ve mevcut kanıt |
|---|---:|---|
| Normal ARAM | 450 | Lobi, sıra, iptal, maç bulundu, kabul, yedekler ve seçim, oyun geçişi. Yeni servis için 450 lobi testi eklenecek. Normal ARAM seçimi ayrı fixture ile doğrulanacak. |
| ARAM Mayhem | 2400 | Lobi, sıra, iptal, maç bulundu, kabul, sunulan kartlardan seçim ve oyun geçişi. Kart akışının bir kısmı eski mock testlerinde var. Yeni serviste ayrı kabul testi çalıştırılacak. |

Ortak testler `QueueScenario::Aram` ve `QueueScenario::Mayhem` ile çalıştırılır. Her senaryo kendi seçim kurallarını doğrular.

| Adım | Kabul ölçütü |
|---|---|
| Lobi oluştur | Servis seçilen senaryonun kuyruk kimliğini döndürür, Unslop doğru modu gösterir |
| Sıraya gir / iptal et | Önce `Searching` + süre, iptal sonrası `Lobby`; sunucu tarafında arama temizlenmiş |
| Maç bulundu | Olay 2 sn içinde, yoklama olmadan Unslop'a ulaşır |
| Kullanıcı kabulü | Yalnızca kullanıcı tıklamasıyla; sunucu `Accepted` onaylar, faz `ChampSelect` olur |
| Normal ARAM seçimi | Atanan şampiyon ve uygun yedekler normal ARAM fixture'ıyla görünür. Geçerli takas sonrası durum sunucu yanıtıyla güncellenir. |
| Mayhem kartları | 2–3 kart görünür. Geçerli kart onaylanır, geçersiz kart reddedilir ve durum yeniden okunur. |
| Oyun başlıyor | Faz `GameStart`'a geçer |
| Servisi durdur / aç | Lobide, aramada, kabulde, seçimde ve oyun başında ayrı ayrı: Unslop bağlantıyı bekler, servis açılınca aynı durumu okur; tekrar kabul/seçim isteği gitmez |

Yeniden bağlanma testleri eski örnekten gecikmiş olayı, snapshot ile olay yarışını ve aynı örnekte revision gerilemesini kapsar. Eski olay yeni durumu ezmemeli. Doğrulanmış gerilemede savunmacı sıfırlama ve tam snapshot uygulanmalı. Mevcut `LcuEvent::Disconnected` temizliği bu protokolün doğrulaması sayılmaz. `cargo test --workspace --locked` tamamı geçmeli.

## B. Canlı bağlantı aşamaları (EUW)

| # | Aşama | Ne yapılacak | Kabul ölçütü | Kanıt |
|---|---|---|---|---|
| 0A | Salt okunur erişim | Riot Client tepsideyken ve `LeagueClient.exe` kapalıyken, servisin kendi kimlik doğrulamasıyla izin verilen bir test lobisini okumasını doğrula. Lobi, sıra veya oyun durumunu değiştirme. | Okuma başarılıysa 1'e geç. Hesap kimliğini okumak tek başına LoL lobi erişimini kanıtlamaz. Erişim yoksa canlı çalışma burada durur. | Doğrulanmadı |
| 1 | Lobi | Test lobisinin modunu ve üyelerini doğrula. | Sunucu yanıtı doğru lobi ve kuyruk kimliğini içerir. | Doğrulanmadı |
| 2 | Sıra | Test ortamında sıraya gir ve iptal et. | Arama ile iptal sunucuda doğrulanır. | Doğrulanmadı |
| 3 | Bulundu ve kabul | Maç bulundu olayını al ve kullanıcı kabulünü ilet. | Sunucu kabulü onaylar ve seçime geçilir. | Doğrulanmadı |
| 4 | ARAM seçimi | İki kuyruk için seçim durumunu ve kullanıcı eylemini ayrı test et. | Sunucu seçimi kesinleştirir. | Doğrulanmadı |
| 5 | Oyun başlatma | Resmi oyuna geçişi doğrula. | Oyun açılır ve `InProgress` algılanır. | Doğrulanmadı |
| 6 | Yeniden bağlanma | İzin verilen test oturumunda yerel servisi yeniden başlat. | Yetkili kaynaktan aynı maç durumu tekrar okunur. | Doğrulanmadı |

Not: Riot Client tepside kalacağı için belleği bütçeye girmez; ayrı satırda raporlanır. 200 MiB bütçesi yalnızca Unslop + servis içindir.

## C. Bellek ölçümü

- Windows MSVC release derlemesi.
- `scripts/Measure-MockRam.ps1` servis adına göre genelleştirilir.
- Aynı senaryo (lobi → sıra → bulundu → seçim → oyun geçişi) 250 ms örnekle ölçülür.
- Faz başına özel çalışma kümesi tepe değeri ve ayrılmış bellek kaydedilir.
- Rapor satırları: Unslop, servis, toplam (bütçeye giren); oyun, Vanguard (`vgc`/`vgk`), tepsideki Riot Client (bütçe dışı).
- Her kuyruk ayrı raporlanır. Kabul için yeni servisin iki senaryodaki örneklenen en yüksek toplam özel çalışma kümesi ≤ 200 MiB olmalı.

| Senaryo | Eski mimari referansı | Yeni servis sonucu |
|---|---|---|
| Normal ARAM (450) | Ölçülmedi | Ölçülmedi |
| ARAM Mayhem (2400) | 113,28 MiB toplam çalışma kümesi | Ölçülmedi |

## D. Güvenlik ve risk çerçevesi

- Oyun sürecine, Vanguard'a veya Riot Client'a müdahale yok: bellek okuma, DLL enjeksiyonu, hook, süreç gizleme, anti-cheat atlatma yok.
- Vanguard'dan kaçma/gizlenme adımları bu plana dahil edilmez; bu konuda yardım sağlanmaz.
- Canlı aşamalara risk derecesi verilmedi. Test kapsamı Aşama 0A'da elde edilen erişim kanıtına göre yeniden değerlendirilir.
- Her canlı aşamada tek değişken değiştirilir; beklenmeyen yanıtta aşama durdurulur ve durum kaydedilir.
- Aşama 2'de sıra, maç bulunmadan iptal edilir. Aşama 3+ yalnızca test hesabıyla denenir.

## Açık sorular

1. Servis kendi kimlik doğrulamasıyla standart LoL test lobisini okuyabiliyor mu?
2. Aynı entegrasyon resmi oyuna geçişi ve yeniden bağlanmayı kapsıyor mu?

## Sıradaki adım

İlk iş `crates/unslop-service` iskeleti, `MockBackend`, snapshot ve revision protokolü ile iki kuyruğun yerel testleri. Canlı eşleştirme aşamaları ayrıca 0A doğrulamasına bağlıdır.

## İlgili belgeler

- [Yerel LCU servis tasarımı](LCU-YEREL-SERVIS.md)
- [LCU araştırması](LCU-ARASTIRMA.md)
- [RAM analizi](RAM-ANALIZI.md)
- [Regresyon notları](REGRESYONLAR.md)
