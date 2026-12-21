# Unslop ile 100 MB sınırı mümkün mü?

19 Aralık 2026 · Windows · Yerel ölçümler ve kamuya açık kaynaklar

## Karar

Mevcut sürümde Unslop, League'in yerel hizmetine bağımlı. Desteklenen açık API'lerle aynı hesapta normal eşleştirme, maç kabulü, şampiyon seçimi, oyun başlatma ve yeniden bağlanmayı baştan sona devralan bir ürün doğrulanamadı. **100 MB sınırı kesin şartsa bu mimariye dayanarak hedef sözü vermemeliyiz.**

İki farklı başarı ölçütünü ayrı tutalım.

1. Kullanıcı yalnızca Unslop ve maç penceresini görür. Arka planda Riot ve League hizmetleri çalışabilir. Unslop bu hedefe yaklaşabilir. Maç bulunduğunda kısa süreli açılma hâlâ canlı test gerektiriyor.
2. Unslop ve lobi için gerekli bütün League bileşenleri birlikte en fazla 100 MB kullanır. En iyimser değerlendirmede bile oyun, Riot Client ve Vanguard bu bütçenin dışında tutuldu. Mevcut ölçüm sınırı aşıyor.

## 19 Aralık akşamı · Maç bulununca arayüz neden açılıyor?

21.15–21.18 ekran görüntülerinde Görev Yöneticisi'nin farklı aramaları aynı işlemleri içeriyor. Her satır tek bir görüntüden alınmıştır. Riot Client, Vanguard, Unslop ve oyun bu toplamlara dahil edilmedi.

| Durum | Görünen League toplamı | Tek satırlı lobiye göre fark |
|---|---:|---:|
| UX kapalı, lobi | 1.271,4 MB | — |
| UX açık, ilk görüntü | 1.952,0 MB | +680,6 MB |
| UX açık, sonraki iki görüntü | 1.776,3 ve 1.771,8 MB | +504,9 ve +500,4 MB |
| Maç bulundu, henüz yanıt verilmedi | 1.550,6 MB | +279,2 MB |

Son görüntüde `LeagueClientUxRender.exe` görünürken Unslop hâlâ `Quit` gösteriyor. İşlem adları gruplanabildiği için farkı kesin UX belleği veya net tasarruf olarak yorumlamamak gerekir.

### Yerel LeagueClient günlüğü

21.18 civarındaki denemede `BeginReadyCheck()` anı sıfır alındı. Zamanlar aynı günlükteki göreli saatten hesaplandı.

| Geçen süre | Gözlenen olay |
|---:|---|
| 2 ms | League çekirdeği UX başlatıyor |
| 24 ms | UX kapatma başlıyor |
| 1.270 ms | UX yüklemenin başarılı olduğunu bildiriyor |
| 8.276 ms | İlk kullanıcı yanıtı kaydediliyor |
| 10.029 ms | Riot normal kapanma zaman aşımını ve zorla sonlandırma girişimini kaydediyor |

Aynı gün iki League oturumunda UX'in maç bulununca başlatıldığı ve ilk saniyede kapatılmaya çalışıldığı sekiz örnek karşılaştırıldı. Başlangıç noktası yine `BeginReadyCheck()`.

| Kapatma başlangıcı | Örnek | Gözlenen sonuç |
|---|---:|---|
| 16–24 ms | 4 | Dördünde de yaklaşık 10 saniyede zaman aşımı |
| 313–327 ms | 4 | Dördünde de 541–595 ms içinde normal kapanış |

Bu gözlemsel karşılaştırma, açılış sürerken erken gelen kapatma isteğinin işlenemediği ihtimalini güçlendiriyor. Günlükler hangi Unslop ikilisinin çalıştığını kanıtlamıyor. Kodda `pace_followup` yalnız önceki işlemden kalan süreyi bekliyor. İlk istekte bekleme sıfır olabilir. Sabit gecikme denemesinde eşleştirme ve kart komutlarını engellememek için REST işçisini uyutmadan yaklaşık 300 ms sonrasına tek bir kapatma planlanmalı. O anda aşama, manuel açma, giriş ve yama durumu tekrar doğrulanmalı.

Önceki şampiyon seçimlerinde Riot'un `show-ux` zamanlayıcıları `BAN_PICK` başlangıcından 5 saniye, `FINALIZATION` başlangıcından 20 saniye sonra çalıştı. Her iki süre de kendi aşamasından itibaren ölçülür. Bir zamanlayıcının çalışması her seferinde yeni işlem açıldığı anlamına gelmez. Bir örnekte ilk iki normal kapanıştan sonra 5 saniyelik zamanlayıcıyla aynı anda üçüncü başlangıç kaydedildi.

**Doğrulama ölçütleri** · Başlangıç sayısı, normal kapanma süresi, zaman aşımı sayısı ve kartlara erişim ayrı izlenmeli. Hızlı kapanış bile sıfır başlangıç hedefini karşılamaz. Pencerenin küçülmesi ve `Quit` yanıtı tek başına başarı sayılmaz.

### 21.25 canlı gözlem

Arama 4,012 saniye sürdü. Aşağıdaki zamanların başlangıcı eşleşme onayının açıldığı `BeginReadyCheck()` kaydıdır. İlk olaylar aktif günlükten, kapanma sonucu ve lobiye dönüş canlı takipten doğrulandı.

| Geçen süre | LeagueClient olayı |
|---:|---|
| 1 ms | UX başlatma |
| 21 ms | UX kapatma başlangıcı |
| 243 ms | UX iletişim bağlantısı hazır |
| 344 ms | Tarayıcı hazır |
| 1.368 ms | Yükleme tamamlandı |
| 10.023 ms | Normal kapanış başarısız, Riot zorla sonlandırma girişimi bildirdi |
| 10.917 ms | Kullanıcı reddetti |
| 13.077 ms | Eşleştirme tekrar kullanılabilir |

Kapatma başlangıcı UX bağlantısından 222 ms önce geldi. Önceki dört erken kapatma örneğine beşincisi eklendi. Bu sırada kabul işlemi veya şampiyon seçimine geçiş olmadı. Zamanlamanın etkisini ayırmak için sonraki karşılaştırmada yalnızca ilk kapatma zamanını değiştirmek gerekir. Hedef, arayüz yüklemesinin tamamlanıp tamamlanmadığını ve normal kapanma süresini ölçmek.

### 320 ms deneme sürümü

`unslop-lcu-ux-320.exe` ilk kapatmayı maç bulunduğunda ve şampiyon seçimine geçildiğinde 320 ms sonrasına planlar. Kabul işlemi sırasında tekrar deneme kaldırıldı. İki seçim zamanlayıcısı da önceki kayıtlardaki yeniden açılma zamanlarını hedefliyor. Bu sürümde hem ilk gecikme hem sonraki denemeler değiştiğinden, ilk kapanışı ve seçimde yeniden açılmayı ayrı değerlendirin.

PowerShell'de proje klasöründen `./scripts/Watch-Ux.ps1 -Replay` son oturumun geçmişini gösterir. `./scripts/Watch-Ux.ps1` yeni olayları Ctrl+C'ye kadar izler. Oturum dosyası değişirse izleyiciyi yeniden başlatın. Araç hiçbir LCU komutu göndermez.

- `start` arayüzün başlatıldığını, `loaded` yüklemenin tamamlandığını belirtir.
- `close` kapatma başlangıcıdır. `quit-reported` tek başına kapanışı doğrulamaz.
- `normal` Riot'un işlemin durduğunu bildirdiğini gösterir. `timeout` normal kapanışın zaman aşımına uğradığını belirtir. `CloseDurationMs` en son kapatma isteğinden bu kayda kadar geçen süredir.

## Bellek hesabı

Kullanıcının ikinci Ayrıntılar görüntüsü tek bir örnek olarak alındı. Ekrandaki K değerleri 1024'e bölündü. İki ekran görüntüsündeki aynı işlemler tekrar toplanmadı. Bu tabloda maç yürütülebiliri görünmüyor.

| Bileşen | Görüntüdeki K | Yaklaşık MiB |
|---|---:|---:|
| LeagueClient.exe | 1.168.104 | 1.140,7 |
| LeagueClientUx.exe | 38.960 | 38,0 |
| Altı LeagueClientUxRender satırı | 358.812 | 350,4 |
| **League toplamı** | **1.565.876** | **1.529,2** |
| RiotClientServices.exe | 282.648 | 276,0 |
| vgc.exe | 500.892 | 489,2 |

Arayüz satırlarının toplamı 388,4 MiB. Bu değer, o örnekte doğrudan hedeflenebilecek bellek miktarını gösterir. Kapatma sonrasında diğer işlemlerin kullanımının sabit kalacağı garanti edilemez. Önceki iki lobi görüntüsündeki görünür League satırlarının farkı yaklaşık 494 MB idi. Unslop o iki ölçümde de açıktı. Dolayısıyla 494 MB'dan bir daha Unslop'u çıkarmak aynı karşılaştırmanın sonucu olmaz.

Unslop için 20 MiB varsaysak bile çekirdek için yaklaşık 80 MiB kalıyor. 1.140,7 MiB'dan 80 MiB'a inmek yaklaşık %93 azalma gerektiriyor. Tek bir görüntü bu tüketimin sabit maliyet, önbellek veya sızıntı olduğunu ayırt edemez.

## Blitz ve diğer örnekler

| Ürün | Doğrulanabilen işlev | Kanıtın sınırı |
|---|---|---|
| [Blitz](https://medium.com/@blitzesports/blitz-desktop-app-faq-troubleshooting-2fc9529319ca) | Blitz'in 2018 tarihli destek yazısı League istemcisini algılamayı ve eşya aktarmayı açıklıyor. | Güncel kapalı kaynak kodu denetlenmedi. Güncel Blitz ile LeagueClient kapalıyken normal sıraya girildiğine dair kanıt bulunamadı. |
| [Porofessor](https://porofessor.gg/download) ve [Overwolf](https://dev.overwolf.com/ow-native/live-game-data-gep/supported-games/league-of-legends-launcher/) | Porofessor hem bağımsız hem Overwolf üzerinden kurulabiliyor. Overwolf şampiyon seçimini başlatıcı olayları arasında belgeliyor. | Bağımsız dağıtım, League sunucu oturumunu devraldığını göstermiyor. |
| [Mobalytics](https://support.mobalytics.gg/hc/en-us/articles/115001840831-Can-I-change-accounts-region-for-TFT-LoL) | League istemcisine giriş yapılınca hesabı algılıyor. | Hesap algılama, normal kuyruk başlatma yetkisini kanıtlamıyor. |
| [League Remote](https://github.com/aimen08/league-remote) ve [League Akari](https://github.com/LeagueAkari/LeagueAkari) | Farklı bir arayüz üzerinden yerel LCU kullanıyorlar. League Remote telefondan kabul ve seçim yapabiliyor. | Bilgisayardaki League hizmetine bağımlılık sürüyor. |
| [League Utility](https://github.com/BainsDev/League-Utility) | Görünmez istemciyle sıraya girme işlevi tanımlıyor. | LeagueClient.exe tamamen kapalıyken çalıştığına veya RAM sınırına ilişkin ölçüm yok. |
| [Mathss18 / lol-headless-client](https://github.com/Mathss18/lol-headless-client) | Yazar, LCU olmadan lobi, sıra, rol ve seçim işlevlerini bildirmiş. [Son ana dal değişikliği](https://github.com/Mathss18/lol-headless-client/commit/e71b2f110ce3ad837d9ec1fbca05d58a9c41277f) 20 Haziran 2024. | Güncel sürüm, oyun başlatma, yeniden bağlanma, ARAM kartları, Riot onayı ve bellek bütçesi doğrulanamadı. Çalıştırılmadı ve hesap verilmedi. |

## Hangi katman gerekli?

[Riot'un mimari yazısı](https://www.riotgames.com/en/news/architecture-league-client-update), tarayıcı arayüzü kapanınca oturum durumunun C++ katmanında korunabildiğini anlatır. O dönem yazıda geçen yaklaşık 20 MB, bugünkü Windows sürümü için bir hedef veya garanti değil.

- [LCU](https://developer.riotgames.com/docs/lol#league-client-api) bu katmana yerel erişim sağlar. Riot, üçüncü taraflara resmi destek garantisi vermiyor ve kullanımın bildirilmesini istiyor.
- [Riot Developer API kataloğu](https://developer.riotgames.com/apis) normal oyuncu için uçtan uca eşleştirme sunmuyor. Riot Sign On hesap ilişkilendirir. Turnuva kodları özel oyunlar içindir. [Riot LoL belgeleri](https://developer.riotgames.com/docs/lol)
- [Game Client API](https://developer.riotgames.com/docs/lol#game-client-api) çalışan oyundan bilgi alabilir. Bu yüzden bir uygulamanın maç içinde çalışması, maç öncesi oturumu kurabildiğini göstermez.
- MCP, başka bir uygulamaya bu işlevleri çağırma arayüzü sağlayabilir. Riot tarafında eksik olan işlevi veya izni sağlamaz.
- [Riot Client](https://support.riotgames.com/en-us/riot/client/riot-client-faq) ile LeagueClient ayrı bileşenler. Riot'un güncel Windows başlatma akışı Riot Client üzerinden geçiyor.

Kurulu sürümün yerel yardım dizininde bellek istatistikleri, etkinlik merkezi önbelleği ve UX işlemleri var. Çekirdeği küçük bir hizmete dönüştüren belgelenmiş bir işlev doğrulanmadı. [Topluluk LCU dizini](https://lcu.kebs.dev/) hem `kill-ux` hem `unload` için arayüz sürecini tarif ediyor. Bellek dökümü, süreç incelemesi, askıya alma ve ayar değişikliği yapılmadı.

## En düşük maliyetli doğrulama

Normal bir oyun oturumunda, aynı yama ve hesapta Görev Yöneticisi'nin Ayrıntılar sekmesindeki aynı bellek sütununu kullan. Her örnekte 15 saniye arayla üç değerin ortancasını yaz. Aynı çalıştırma içinde lobiye dönmeden maç ve lobi değerlerini karşılaştırma.

| Ölçüm | LeagueClient | UX ve render toplamı | Unslop | Not |
|---|---:|---:|---:|---|
| A · Temiz girişten 2 dakika sonra | | | kapalı | Orijinal lobi |
| B · Unslop açıldıktan 2 dakika sonra | | | | Aynı lobide UX kapalı |
| C · Birinci maçın 5. dakikası | | | | Oyun RAM'ini ayrı kaydet |
| D · İlk maçtan 2 dakika sonra | | | | B ile aynı lobi ve UX durumu |
| E · Üçüncü maçtan 2 dakika sonra | | | | B ile aynı lobi ve UX durumu |

- **Net kazanım** A'daki toplamdan B'deki toplam çıkarılır. Unslop yalnızca B tarafına eklenir. Riot Client ve Vanguard ayrıca izlenebilir.
- **B yüksek ve D/E benzerse** çekirdek kullanımının büyük kısmı baştan geliyor. UX optimizasyonuyla 100 MB hedefini kapatmak için kanıt yok.
- **B düşük ve D/E artıyorsa** temiz başlangıç testi tekrarlanır. Artış tekrarlanıyorsa Riot'a sürüm, süre ve ölçüm tablosuyla performans sorunu iletilir. [Riot geçmişte benzer bellek sorunlarını düzeltmiş](https://www.leagueoflegends.com/en-us/news/dev/client-cleanup-2020-recap-what-s-ahead/). Bu gözlem tek başına sızıntıyı kanıtlamaz.
- **B'de UX satırları kalıyorsa** Unslop'un durum göstergesi ve kapatma zamanlaması üzerinde çalışılır. `Quit` yanıtı boşaltılmış bellek miktarı değildir.

## 100 MB kesin şartsa

[Riot Developer Portal](https://developer.riotgames.com/policies/general) üzerinden ürünün kapsamını ve alternatif arayüze izin verilip verilmediğini netleştirmek ilk karar noktası. Özellikle istemcisiz eşleştirme, maç kabulü, şampiyon seçimi, yerel oyunu başlatma ve yeniden bağlanma için desteklenen bir ortak API veya düşük bellekli Riot çalışma modu olup olmadığı sorulmalı. Doğrulanmış erişim olmadan bağımsız sunucu bağlantısını üretim planına almamak gerekir.

Riot'un [üçüncü taraf uygulama açıklaması](https://support.riotgames.com/en-us/riot/events/third-party-applications) oyuncu adına otomatik işlem yapan özellikler hakkında uyarıyor. Unslop'ta otomatik kabul gibi özellikler için ayrıca görüş alınmalı. LCU kullanımı tek başına onay anlamına gelmiyor.
