# Unslop için yerel LCU servis tasarımı

> **21 Aralık 2026 güncellemesi.** Canlı yön, Riot entegrasyon başvurusu yerine resmi istemcinin sunucu davranışını taklit eden hafif servis olarak belirlendi. Güncel plan, Riot Client açık oturumu, EUW aşamaları ve bellek ölçütleri: [CANLI-ISTEMCI-PLANI.md](CANLI-ISTEMCI-PLANI.md). Bu belgedeki Riot entegrasyonu değerlendirmesi arşiv olarak kalıyor.

**Hedef 200 MiB.** Bütçe, Unslop arayüzü ve onun konuştuğu yerel servisin toplamı. Oyun, Riot Client ve Vanguard ayrı ölçülür. Mevcut ölçümlere göre Unslop için 40–50 MiB ayırınca servise 150–160 MiB kalır. Bu değerler bütçe. Bu prototip için henüz canlı oyun veya bellek sonucu yok.

## Araştırma

| Seçenek | Belgelenen işlev | Bu proje için sonuç |
|---|---|---|
| League Client API | Arayüz ile Riot platformuna bağlanan yerel League bileşeni arasındaki iletişim | Mevcut Unslop'u çalıştırıyor. Lig çekirdeğini koruyor ve üçüncü taraf kullanımı resmen desteklenmiyor. |
| Riot Games API | Hesap, derece, maç geçmişi, şampiyon ve diğer ürün verileri | Normal sıra, şampiyon seçimi, maç başlatma ve tekrar bağlanma için belgelenmiş uç nokta bulunamadı. |
| Tournament API | Turnuva kodu ve özel oyun lobisi, lobi olayları ve maç sonucu geri çağrısı | Normal eşleştirme ve oyun istemcisini başlatma ihtiyacını kapsamıyor. |
| Live Client Data | Çalışan oyundan yerel maç verisi | Maç öncesi akışı yönetemiyor. Mevcut salt okunur MCP köprüsü için kullanılabiliyor. |
| Data Dragon | Sürüm bazlı şampiyon, eşya ve ilgili statik veri | Test kataloğuna kaynak olabilir. Hesap sahipliği veya maç durumunu temsil etmez. |
| GitHub'daki LCU sarmalayıcıları | Mevcut LCU'ya HTTP ve olay erişimi | Örneğin lcu-driver, League'in yerel API'sine bağlanıyor. Belgelenmiş bir çekirdek ikamesi sunmuyor. |

Kaynaklar [Riot API kataloğu](https://developer.riotgames.com/apis), [League geliştirici belgeleri](https://developer.riotgames.com/docs/lol), [Riot istemci mimarisi](https://www.riotgames.com/en/news/architecture-league-client-update) ve [lcu-driver projesi](https://github.com/sousa-andre/lcu-driver).

Canlı ölçümde Unslop açılmadan önce LeagueClient.exe 1.134,8 MiB kullandı. Mevcut hizmeti koruyarak iki uygulamanın toplamını 200 MiB'a indiren bir yol doğrulanmadı. MCP, mevcut işlevleri farklı bir arayüzle sunuyor ve Riot'ta yeni bir yetki oluşturmuyor. [Canlı ölçümler](RAM-ANALIZI.md)

## GitHub'daki ikame girişimleri

- [Mathss18 LoL Headless Client](https://github.com/Mathss18/lol-headless-client) · TypeScript betasının League açık olmadan lobi, sıra ve şampiyon seçimi yaptığı geliştirici tarafından bildiriliyor. [Son commit 20 Haziran 2024](https://github.com/Mathss18/lol-headless-client/commit/e71b2f110ce3ad837d9ec1fbca05d58a9c41277f). GitHub'da release görünmüyor. Güncel yamada maç başlatma, yeniden bağlanma ve RAM ölçümü doğrulanamadı.
- [BakaFT kopyası](https://github.com/BakaFT/lol-headless-client) ve xBaank kopyası · GitHub'da görünen son commit aynı ve 25 Nisan 2023 tarihli. [Ayrı arayüzün](https://github.com/Mathss18/lol-headless-client-ui) son commit'i Mayıs 2024, yayımlanmış release görünmüyor. Bu depolar güncel uyumluluk kanıtı sunmuyor.
- [LegendaryClient](https://github.com/SightstoneOfficial/LegendaryClient) ve [Sightstone](https://github.com/SightstoneOfficial/Sightstone) · LegendaryClient eski bir ARAM demosuna bağlantı veriyor. Son kod commit'i 2016, arşiv tarihi 2026. Devamı Sightstone düşük RAM ve Ultra Light sürümü hedeflemiş, fakat README projenin sona erdiğini belirtiyor.
- [LeagueSandbox](https://leaguesandbox.github.io/) · LoL 4.20 için ayrı oyun sunucusu. [Depo 2022'de arşivlendi](https://github.com/LeagueSandbox/GameServer). Eski bir sürümün ayrı sunucuda çalışması güncel Riot eşleştirmesi için kanıt sağlamıyor.
- [Blitz](https://ads.blitz.gg/) ve [Lightrift](https://github.com/ElCabrii/Lightrift) · Maç öncesi ayar veya oyun içi bilgi sunan yardımcı uygulamalar. Blitz'in kendi [eski destek yazısı](https://medium.com/%40blitzesports/blitz-desktop-app-faq-troubleshooting-2fc9529319ca) League istemcisini algılamayı anlatıyor. Çekirdeği kaldırdıklarına dair kanıt bulunamadı.

Araştırma kamuya açık belgeler, commit geçmişi ve yayın sayfaları üzerinden yapıldı. Üçüncü taraf istemciler çalıştırılmadı. Güncel Riot sunucularında LeagueClient.exe kapalıyken maça giren, yeniden bağlanan ve en fazla 200 MiB tükettiği ölçülen bir örnek bulunamadı.

Riot 2027 için yeni League istemcisini doğruladı. Aralık 2026 geliştirici duyurusuna göre New Dawn'ın ocaktaki tanıtımından sonra API değişiklikleri hakkında bilgi verilecek. Riot bu duyurularda üçüncü taraflara eşleştirme erişimi veya bellek hedefi taahhüt etmiyor. [Riot Client SSS](https://support.riotgames.com/en-us/riot/client/riot-client-faq) · [Riot DevRel Aralık 2026](https://developer.riotgames.com/devrel-update-december-2026.html)

## Bağlantı ve test planı

1. **Genel veri.** Data Dragon sürüm listesini Unslop'un mevcut Rust kodundan çağır. Bu kontrol için Riot hesabı, LCU bağlantısı veya API anahtarı gerekmiyor. Entegrasyon hatasını komutun çıkış kodundan ayırt et. [Sürüm listesi](https://ddragon.leagueoflegends.com/api/versions.json)
2. **Oturum ve maç akışı.** Mock serviste lobi, sıra, kabul, seçim ve maç sonunu çalıştır. Mock durduğunda Unslop'un aynı kaynağı beklediğini ve servis yeniden başladığında bağlandığını doğrula. Bu adım sentetik verilerle yerel protokolü sınar.
3. **Gerçek veri erişimi.** Riot API kataloğunda hesap ve maç geçmişi için yayımlanan erişim yöntemini kullan. Canlı maç verisini oyun çalışırken yerel Game Client API ile, turnuva kodlarını özel oyun akışı içinde değerlendir. [API kataloğu](https://developer.riotgames.com/apis) · [League geliştirici belgeleri](https://developer.riotgames.com/docs/lol)
4. **Canlı maç ve bellek ölçütü.** Normal eşleştirme, şampiyon seçimi, başlatma ve yeniden bağlanma için yayımlanmış entegrasyon bulunması canlı testin önkoşulu. Yerel prototipe ayrıca 200 MiB bütçe testi uygulanabilir. İki sonucun kapsamını ayrı raporla.

Data Dragon kontrolünü depodan `cargo run --locked -p unslop-data --example data_dragon_version` ile çalıştır. Komut başarılıysa genel listede ilk gelen sürümü yazdırır. Bölgesel istemci sürümü farklı olabilir.

## Gerçek eşleştirmeyi devralma planı

Hedef, `LeagueClient.exe` çalışmadan Unslop'tan normal ARAM sırasına girip oyunu başlatmak. Riot Launcher penceresini açmak test şartı değil. Sistem tepsisinde kalan Riot Client'ın RAM'i ayrı raporlanır. 200 MiB bütçesi Unslop ile yeni servisin toplam özel çalışma kümesine uygulanır.

| Aşama | Geçiş ölçütü |
|---|---|
| 1. Bağımsız yerel servis | Unslop kendi `mock-lcu` servisine bağlanıyor. Sentetik lobi, sıra, maç kabulü, ARAM kart seçimi ve servis yeniden başladıktan sonra bağlantı doğrulanıyor. Bu geliştirme Riot API erişimi veya yanıtı gerektirmiyor. |
| 2. İlk canlı bağlantı | Canlı lobiye erişim sağlayan bir entegrasyon varsa, onaylı test ortamında servis bağlanıp lobi durumunu okuyabiliyor. League çekirdeği çalışmıyor. |
| 3. Eşleştirme | Unslop'tan sıraya giriş ve iptal sunucuda doğrulanıyor. Sıraya tekrar girildiğinde maç bulundu olayı geliyor ve oyuncunun kabulü onaylanıyor. Bağlantı koparsa son durum tekrar okunuyor. |
| 4. Seçim ve oyun | Sunulan ARAM kartları UI'da görünüyor, seçilen kart sunucu tarafından doğrulanıyor ve oyun normal şekilde açılıyor. Yeniden bağlanma ayrıca doğrulanıyor. |
| 5. Bellek | Unslop ve yeni servisin özel çalışma kümeleri aynı anda ölçülüyor. Lobiden oyun açılışına kadar gözlenen en yüksek toplam 200 MiB'ı geçmiyor. Riot Client, oyun ve Vanguard ayrı satırlarda raporlanıyor. |

Riot geliştirici desteğine yöneltilecek soru şudur. Normal LoL eşleştirmesi için `LeagueClient.exe` olmadan çalışabilen yetkili bir entegrasyon veya test ortamı var mı? Varsa lobi, sıraya giriş ve iptal, maç bulundu olayı ve kabul, ARAM seçimi ve oyuna geçiş için hangi yetkiler sağlanıyor?

Yerel servis geliştirmesi birinci aşamada başlıyor. Canlı bağlantı için gereken entegrasyon kamuya açık katalogda doğrulanmadı. Canlı test bağlantısı kullanılabilir hale geldiğinde önce lobi okuma, ardından sıraya giriş ve iptal denenir.

### Riot Developer Relations başvuru taslağı

[Developer Relations talep formu](https://support-developer.riotgames.com/hc/en-us/requests/new) geliştirici hesabıyla oturum açılmasını istiyor. [Genel API kataloğunda](https://developer.riotgames.com/apis) normal eşleştirme için uç nokta görünmüyor. [RSO belgeleri](https://developer.riotgames.com/docs/lol#rso-integration) hesap ilişkilendirme akışını açıklıyor. Bu taslak gönderilmedi.

**Subject** · Supported integration for standard League of Legends matchmaking

Hello Developer Relations,

I'm developing Unslop LCU, a lightweight native Windows interface for League of Legends. Does Riot offer an approved integration or partner sandbox that lets a third-party app read the state of a standard League lobby while `LeagueClient.exe` is not running?

If that is available, could you point me to the onboarding process, supported authentication, and permitted operations? For an initial test I would only read the state of a test lobby. For later testing I'd like to know whether the integration covers entering and leaving a standard ARAM queue, receiving and accepting a match offer, submitting a player-selected champion card, and handing off to the official game executable.

Thank you.

## İlk uygulama

Unslop'un ekranları ve mevcut REST/WAMP bağlantısı korunuyor. `mock-lcu`, tek yerel portta sentetik giriş, lobi, sıra, maç onayı, şampiyon seçimi ve maç sonu durumlarını sağlıyor. Normal mod mevcut Riot LCU'ya bağlanabiliyor. `--mock-lockfile` modunda kaynak sabit. Uygulama yalnızca belirtilen dosyadaki `mock-lcu` kaydını okuyor. Dosya eksik veya başka bir istemciye aitse bağlantı bekliyor. Mod içinde dosya değiştirme komutları yok sayılıyor. Riot penceresini küçültme, yeniden açma amaçlı panik kancası ve gerçek rün şablonu deposu devreye alınmıyor.

Windows'ta iki ayrı PowerShell oturumu kullan. Dosya adı Riot kurulumunun dışındaki test dosyasına karşılık gelir.

Mock işareti kaynak seçimi içindir. Testi servisin kendi oluşturduğu dosyayla başlat.

```powershell
cargo run --locked --release -p mock-lcu -- --lockfile "$env:TEMP\unslop-local-mock.lockfile"
```

```powershell
cargo run --locked --release -p unslop-ui -- --mock-lockfile "$env:TEMP\unslop-local-mock.lockfile"
```

## Başarı ölçütleri

1. **Yerel prototip.** Sentetik lobi, sıra, kabul, seçim ve maç sonu mevcut arayüzde görüntülenir. Mock bağlantısı kesilince Unslop aynı kaynağı bekler. Sahte veriler gerçek hesap durumuyla karışmaz.
2. **Bellek bütçesi.** İki release sürecinin aynı anda özel çalışma kümesini ve ayrılmış belleğini lobi, sentetik seçim ve maç sonu boyunca ayrı kaydet. Boşta ve geçişteki tepe değerlerini raporla. 200 MiB'ı sağlayan sentetik ölçüm, yalnızca yerel mimari için geçerli.
3. **Canlı doğrulama.** Riot'un desteklediği bir entegrasyon ortaya çıkarsa, çekirdek kapalıyken normal lobi, eşleştirme, şampiyon seçimi, oyun başlatma, yeniden bağlanma ve maç sonunu doğrula. Başarı için oyun akışı ile 200 MiB bütçesi aynı testte sağlanmalı. Bu adım için gereken canlı entegrasyon mevcut belgelerde bulunamadı.

Windows'ta derleme kontrolü ve 33 test geçti. Bunlar sentetik maç akışını, mock kaynağının sabit kalmasını ve servis yeniden açıldığında aynı dosyadan bağlantının kurulmasını kapsıyor. Canlı Riot eşleştirmesinde bellek ölçülmedi.

### Yerel RAM ölçümü

`scripts/Measure-MockRam.ps1` güncel release sürümlerini geçici bir mock dosyasıyla başlatır. ARAM Mayhem lobisinden maç sonuna kadar her aşamada 250 ms arayla sekiz örnek alır. Toplam çalışma kümesini ve özel ayrılmış belleği ayrı sütunlarda verir. Toplam çalışma kümesi 200 MiB'ın altında kalırsa örneklenen toplam özel çalışma kümesi de bu sınırın altındadır. Grafik sürücüsüne ait GPU belleği ve örnekler arasındaki kısa tepe değerleri bu ölçüme dahil değildir.

Windows MSVC release koşusunda 9 sentetik aşamadan toplam 72 örnek alındı. Aşağıdaki değerler toplam çalışma kümesinin en yüksek olduğu örnekteki iki süreçten gelir.

| Aşama | Unslop (MiB) | Mock servis (MiB) | Toplam (MiB) |
|---|---:|---:|---:|
| Lobi | 96,44 | 14,96 | 111,40 |
| Sıra | 96,51 | 14,97 | 111,48 |
| Maç bulundu | 97,91 | 14,97 | 112,88 |
| Şampiyon seçimi | 98,13 | 15,00 | 113,13 |
| Oyun başlıyor | 98,13 | 15,00 | 113,13 |
| Oyun sürüyor | 98,19 | 15,00 | 113,19 |
| İstatistik bekleniyor | 98,22 | 15,00 | 113,22 |
| Maç sonuna geçiş | 98,26 | 15,02 | 113,28 |
| Maç sonu | 97,74 | 14,99 | 112,73 |

En yüksek toplam özel ayrılmış bellek 59,95 MiB oldu. Aşamalar mock servisin yanıtlarından doğrulandı ve Unslop'un mock penceresinin açıldığı kontrol edildi. Ham örnekler `target/mock-ram-samples.csv` dosyasında. Bu ölçüm sadece Unslop ve mock sürecini kapsar.

```powershell
cargo build --locked --release --target x86_64-pc-windows-msvc -p unslop-ui -p mock-lcu
.\scripts\Measure-MockRam.ps1 `
  -MockExe .\target\x86_64-pc-windows-msvc\release\mock-lcu.exe `
  -UiExe .\target\x86_64-pc-windows-msvc\release\unslop-lcu.exe
```
