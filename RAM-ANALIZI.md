# LeagueClient çekirdeği · 2. aşama

20 Aralık 2026 · Temiz başlangıç ve 19 Aralık testleri

## 20 Aralık · Maç öncesi başlangıç ölçümü

10.46.26 oturumu, iki görüntüde de LeagueClient.exe PID 3544. Görev Yöneticisi Ayrıntılar ekranındaki K değerleri 1024'e bölündü.

| Bileşen | 10.58 UX açık | 11.00 UX kapalı |
|---|---:|---:|
| LeagueClient.exe | 1.134,9 MiB | 1.135,3 MiB |
| Arayüz ve altı render işlemi | 391,0 MiB | 0 MiB |
| Görünen League toplamı | 1.525,9 MiB | 1.135,3 MiB |

Günlükte UX kapanışı oturumun 712,417. saniyesinde başladı ve 712,801. saniyesinde tamamlandı. Süre 384 ms. Ekran saatleri dakika hassasiyetinde. İkinci ölçümde aradan tam 120 saniye geçtiği doğrulanamıyor.

Çekirdek yalnızca 360 KiB arttı. Yaklaşık 1,11 GiB kullanım maç öncesinde de var. Öncelik başlangıç yükü. Ölçüm ek bir bellek sızıntısını kanıtlamaz veya dışlamaz. League toplamındaki 390,6 MiB azalma, Unslop ikinci görüntüdeki filtrede yer almadığından sistemin net kazancını göstermez.

## Başlangıçta yüklenen bileşenler

İlk üç ana günlükte Plugin Manager tarafından başlatıldığı bildirilen 117 farklı `rcp-be-*` adı birebir aynı. Erken kapanış oturumunda da 117 farklı ad kaydedildi. Zamanlar günlük başlangıcından itibaren saniye cinsinden.

| Oturum | UX başladı | Tek primary.memoryuse örneği | O sırada hazır | Eklenti başlatma bitti | UX yüklendi |
|---|---:|---:|---:|---:|---:|
| 19 Aralık 21.29.56 | 0,169 | 1,681 | 19/117 | 13,996 | 15,757 |
| 19 Aralık 21.59.10 | 0,178 | 1,692 | 19/117 | 15,263 | 17,026 |
| 20 Aralık 10.46.26 | 0,780 | 2,318 | 14/117 | 16,999 | 19,885 |
| 20 Aralık 18.07.24 | 0,758 | 3,294 | 21/117 | 19,523 | — |

Sabah oturumunda mağaza 2,405, envanter 2,531, şampiyon seçimi 3,417, sohbet 5,130, TFT 8,056, ganimet 9,875 ve oyun verisi envanteri 13,808 saniyede hazırlandı. Bunlar tamamlanma anları. Bellek örneğinden sonra 103 eklenti daha hazırlandı. Eklenti başına RAM veya UX kapanınca hangi kaynakların bırakıldığı günlükten hesaplanamıyor. [Riot'un mimari açıklaması](https://www.riotgames.com/en/news/architecture-league-client-update) arka uç eklentileri arasındaki bağımlılıkları açıklıyor. Bu incelemede bileşenleri bağımsız kapatmaya yönelik desteklenen bir seçenek doğrulanmadı.

Yerel tercihlerde `potatoModeEnabled` ve `closeLeagueClientDuringGame` açık. İlk bağlantıda Unslop, giriş, yama ve aşama kontrolünün ardından lobi, katalog ve sosyal veriler dahil ek okumalar yapıp otomatik UX kapanışını değerlendiriyor. 712 saniye League oturumunun yaşı. Unslop'un ne kadar beklediği buradan çıkarılamaz.

## Ölçülebilen kısım

Kaynaklar kullanıcının Görev Yöneticisi görüntüleri ve aynı bilgisayardaki LeagueClient günlükleri. Saatler yerel ve ekran görüntülerinde dakika hassasiyetinde. Maç sayısı günlükteki GameStart çıkışı ile InProgress çıkışı çiftlerinin sayısı. Çekirdeğin satırı, önceki Ayrıntılar görüntüsüne ve UX kapandıktan sonra kalan tek League satırına göre eşleştirildi. İşlemler ekranındaki ad tek başına yürütülebilir dosyayı kesin olarak tanımlamıyor.

| Oturum başlangıcı | Görüntü | Biten maç | Ölçüm koşulu | Kalan League satırı | Unslop |
|---|---|---:|---|---:|---:|
| 19.13.00 | 20.49 | 4 | Lobi, UX kapandı | 1.149,2 MB | 100,2 MB |
| 19.13.00 | 21.15 | 5 | Lobi, UX kapalı | 1.271,4 MB | Görünmüyor |
| 21.59.10 | 22.22 | 1 | Sırada, UX kapalı | 1.156,1 MB | 47,5 MB |
| 21.59.10 | 22.23 | 1 | Maç bulundu | 1.156,1 MB | 47,9 MB |

- İlk iki örnekte fark **+122,2 MB**. Arada bir maç, birden fazla UX açılışı ve kapanma zaman aşımları var. Kapanıştan ölçüme kadar geçen süreler de farklı. Bu tek farktan maç başına büyüme veya sızıntı sonucu çıkarılamaz.
- Yeni oturumda ilk maçtan sonra bile 1.156,1 MB görülüyor. Yüksek kullanım için çok sayıda maç gerekli görünmüyor. Temiz giriş ölçümü olmadığı için ilk maçın payı bilinmiyor.
- 22.22 ve 22.23 görüntülerinde ana satır değişmemiş. Aynı aralıkta günlükte UX başlangıcı 1.428.614 ms, normal duruş 1.429.175 ms. 561 ms süren bir açılış iki ekran görüntüsü arasında kaybolabilir. Anlık tepe bellek ölçülmedi.
- Önceki açık/kapalı karşılaştırmasında UX ile gelen ek League satırları yaklaşık 500–681 MB tutuyordu. Bu miktar yukarıdaki kapalı değerlerden tekrar düşülemez.

## Ölçülemeyen kısım

19 Aralık'a ait altı ana günlükte `perf.primary.memorypvt` ve `perf.primary.memoryuse` alanları oturum başına yalnızca bir kez görünüyor. Birim ve kapsamları Görev Yöneticisi sütunuyla eşleştirilemedi. Bunları temiz lobi ölçümü olarak kullanmadık. Maç sırasındaki çekirdek belleği, özel ayrılmış bellek, önbellek payı ve eklenti bazında tüketim bilinmiyor.

Windows süreç sayaçları için otomatik onay reddedildi. Yeni bir süreç ölçümü alınmadı. Programlar yeniden başlatılmadı, maç veya istemci ayarları değiştirilmedi.

## Sonraki karşılaştırma

20 Aralık akşamı Unslop Friends önce açıldı. Aynı PID'ye ait Riot günlüğünde UX 20,835 saniyede durdu ve UX yükleme tamamlandı işareti bulunmadı. Ekranda LoL açılış logosu kaldı. Görev Yöneticisi'nin İşlemler ve Ayrıntılar sekmelerinde çekirdek yaklaşık aynı değerde göründü. İkinci görselin saati görünmüyor. Üçüncü görsel 18.11'i gösteriyor, dolayısıyla 10 dakikalık örnek olarak kullanılamaz.

| Oturum | UX duruşundan sonra | Özel çalışma kümesi | Ayrılmış bellek |
|---|---|---|---|
| 20 Aralık 10.46.26 | Maç öncesi, yaklaşık 2 dk | 1.135,3 MiB | — |
| 20 Aralık 18.07.24, erken kapanış | Saat görünmüyor (İşlemler) | 947,5 MB | — |
| 20 Aralık 18.07.24, erken kapanış | Yaklaşık 3–4 dk (Ayrıntılar) | 947,5 MiB | — |

Ayrıntılar sekmesindeki 970.288 KiB, önceki 1.162.512 KiB ölçümünün 187,7 MiB (%16,5) altında. Bu fark iki farklı oturumda gözlendi. Erken kapanışın kalıcı ve tekrarlanabilir kazancı ile logosuz başlangıçta ne kadarının korunacağı henüz ölçülmedi.

## Aynı oturumda UX'i yeniden açıp kapatma

18.26 ve 18.28 görüntülerinde LeagueClient.exe hâlâ 4056 numaralı PID ile çalışıyordu. Riot günlüğünde UX yaklaşık 18.24.21'de yeniden başladı, 18.24.24'te yüklemeyi tamamladı ve 18.27.43'te durdu. İlk görüntüde ana ekran açık, ikincisinde UX işlemleri ve açılış logosu görünmüyor.

| Görev Yöneticisi, Ayrıntılar | 18.26 UX açık | 18.28 UX kapalı |
|---|---:|---:|
| LeagueClient.exe | 1.016,5 MiB | 1.016,8 MiB |
| UX ve altı render işlemi | 394,5 MiB | 0 MiB |
| Görünen League toplamı | 1.411,1 MiB | 1.016,8 MiB |

Görünen League toplamı 394,3 MiB azaldı. Çekirdek 240 KiB arttı. Yeniden açıp kapattıktan sonraki çekirdek değeri aynı oturumun ilk erken kapanış ölçümünden 69,2 MiB yüksek, sabahki kapalı UX ölçümünden 118,5 MiB düşük. İlk ölçümle arada zaman geçtiği için 69,2 MiB farkın ne kadarının UX yüklenmesine bağlı olduğu bilinmiyor. Karşılaştırma aynı çekirdekte UX'in yeniden açılmasını kapsıyor. Tam yüklenmeyi bekleyip kapatan yeni bir League oturumunun RAM değeri henüz ölçülmedi.

## Çekirdek RAM'i için ilerleme planı

**Başlangıç referansı.** Arayüz kapalıyken ölçülen çekirdek değerleri 947,5–1.135,3 MiB. Aynı PID üzerinde son UX kapatması çekirdekte 240 KiB değişim ve görünen League toplamında 394,3 MiB azalma getirdi. Bundan sonraki kazanımlar ayrı ayrı çekirdek, UX ve Unslop için kaydedilecek.

1. **Logosuz temiz açılış.** Bir sonraki doğal açılışta ana ekran yüklendiğinde UX'i kapat. Önceki denemede ana ekran aynı PID'de yeniden açılmıştı. Bu ölçüm yeni League oturumunda alınacak. UX kapandıktan 2 ve 10 dakika sonra Ayrıntılar'da LeagueClient.exe için aynı bellek sütununu ve Ayrılmış boyut (Commit size) sütununu kaydet. Günlükten yükleme ve kapanış zamanlarını eşleştir. Çalışma kümesi düşerken ayrılmış bellek aynı kalıyorsa ayrılan bellek miktarında düşüş kaydetme.
2. **Unslop'un başlangıç okumalarını ayır.** Gerekirse aynı yama ve hesapta, eşit oturum yaşında iki logosuz ölçüm karşılaştır. Birinde Unslop bağlantısı baştan açık olsun. Diğerinde Unslop'u ana ekran hazır olana kadar kapalı tut ve açar açmaz UX'i kapat. Her ikisinde UX kapanışı ana ekran hazır olduğunda yapılmalı. Tekrarlanan fark görülürse katalog, rün ve arkadaş okumalarını bir sonraki denemede ihtiyaç anına bırakmanın etkisini ayrı ölç. Bu, deney tasarımıdır. Çekirdek kazancı varsayılmaz.
3. **Karar.** Taban değer tekrar yaklaşık 1 GiB çıkarsa başlangıç zamanlamasını UX kazancı olarak izle. Normal kullanımda zamanla büyüme görülürse ayrıca kaydet ve doğal oturum sonlarında yeniden başlatmanın ne kadarını geri aldığını ölç. Eklenti başına tüketim ve desteklenen bir çekirdek küçültme seçeneği doğrulanana kadar bir eklentiye RAM kazancı yazma.

Yaklaşık 1.017 MiB'tan 100 MiB'a inmek çekirdekte yaklaşık %90 azalma gerektiriyor. Unslop da 100 MiB bütçesine dahilse gereken çekirdek düşüşü daha büyük. Mevcut LCU, League'in yerel hizmeti olduğundan çekirdeğin kapatılması lobi işlevini de kaybettirir. [Riot Developer Portal](https://developer.riotgames.com/docs/lol)

## Canlı masaüstü testi · 20 Aralık 18.37

Boştaki League oturumu Unslop'un normal çıkış menüsünden kapatıldı. Yeni oturum Riot Client'ın Play düğmesinden açıldı. Unslop, orijinal arayüz yüklenene kadar kapalı tutuldu. Ölçümler Görev Yöneticisi'nin görünür Ayrıntılar tablosundan okundu.

| PID 6348 | Çekirdek | UX ve render | Görünen League toplamı |
|---|---:|---:|---:|
| Açılış sürerken, Unslop kapalı | 637,5 MiB | — | — |
| Ana ekran hazır, Unslop kapalı | 1.004,7 MiB | 501,9 MiB | 1.506,7 MiB |
| Unslop bağlandı, UX kapandı | 1.091,7 MiB | 0 MiB | 1.091,7 MiB |

Günlükte 117 eklentinin başlatma aşaması 16,729 saniyede bitti. UX yükleme tamamlandı işareti 54,946 saniyede, UX kapanışı 77,853 saniyede geldi. Çekirdek tek başına Unslop açılmadan 1.004,7 MiB'a ulaştı. İki ölçüm arasında 86,9 MiB büyüdü. Bu sürede League açılıştan sonra çalışmaya devam etti ve Unslop ilk bağlantısını yaptı. Görev Yöneticisi görüntülerinden bu iki etkinin payı ayrıştırılamıyor.

### İkinci temiz açılış · 18.40

PID 2748'de aynı 117 eklenti başlatıldı. UX yüklemesi 17,727 saniyede tamamlandı. Unslop kapalıyken çekirdek, ana ekranın ilk ölçümündeki 769.128 KiB'tan (751,1 MiB) 18.41.33'te 1.162.012 KiB'a (1.134,8 MiB) yükseldi. Bu artışın tamamı Unslop bağlantısından önce gerçekleşti.

|  | 18.41.33 Unslop kapalı | 18.41.43 Unslop bağlı, UX kapalı |
|---|---:|---:|
| LeagueClient.exe | 1.162.012 KiB | 1.162.032 KiB |
| UX ve altı render işlemi | 411,3 MiB | 0 MiB |

UX 91,485 saniyede durdu. Çekirdek yalnız 20 KiB değişti ve görünen League toplamı 411,3 MiB düştü. Bu kontrol, yaklaşık 1,1 GiB taban değerin Unslop'un ilk okumaları olmadan da oluştuğunu gösteriyor. İlk bağlantıdaki okumaları azaltmanın bu tabanı anlamlı biçimde indireceğine dair ölçüm yok. Ölçülen sütun etkin özel çalışma kümesi. Görev Yöneticisi'nin ayrıcalık seviyesi nedeniyle ayrılmış bellek sütunu otomasyonla eklenemedi. İstemci ayarlarında düşük özellik modu ve oyun sırasında istemciyi kapatma açıktı. Test sonunda League oturumu açık, orijinal UX kapalı ve Unslop bağlı bırakıldı. Oto UX Kapat test öncesindeki kapalı durumuna getirildi.

## Tekrar üretme

`./scripts/Measure-LeagueStartup.ps1 -Path '<dosya>_LeagueClient.log'` başlangıç tablosunu milisaniye olarak üretir. `-ListPlugins` her eklentinin ilk tamamlanma anını verir. Eksik zamanlar boş kalır.

`./scripts/Measure-LeagueSession.ps1 -Path '<dosya>_LeagueClient.log'` kayıtlı günlükten yalnızca süre ve olay etiketleri çıkarır. İki oturumun kişisel veri içermeyen çıktıları `target/session-19-13-00.csv` ve `target/session-21-59-10.csv` altında. Bunlar RAM örnekleri içermez. `LastUxMarker` son günlük işaretidir. `ExitToUxStartMs` bir oyun aralığından sonraki ilk UX açılışına kadar geçen süreyi verir, açılışın nedenini göstermez.
