# 20 Aralık 2026 · Kullanıcı test notları

Özel görseller bu incelemede açılamadı. Arayüz gözlemleri kullanıcının aktardığı test notuna dayanıyor. Aşağıdaki kayıtlar açık.

## 1. Kostüm listesi ve etkin seçim

Şampiyon seçilince sahip olunan kostümler menüde görünmüyor. Yalnız “Klasik” var. Kullanıcı maçta sahip olduğu başka bir kostüm gördüğünü düşünüyor. Son kullanılan kostüm olabileceği tahmin ediliyor. Hangi kostümün kullanıldığı doğrulanmadı.

**Doğrulama** · Sahip olunan birden fazla kostümü olan bir şampiyonda liste ile etkin seçimi karşılaştır. Seçime dokunmadan başlatılan maç ve elle yapılan seçim ayrı kontrol edilmeli. Veri gelmeden “Klasik” etkinmiş gibi gösterilmemeli.

## 2. Maç sonu Riot arayüzü

Maç sonrasında orijinal istemci kendiliğinden açılmış. İlk görüntüde Riot takdir ekranı ve Unslop, ikinci görüntüde Riot Ustalık ekranı ve Unslop maç sonu tablosu birlikte görülmüş. Sonraki maç bulunduğunda orijinal istemci tekrar kapanmış.

**Günlükle doğrulanan bölüm** · 21.59.10 oturumunda altıncı oyun aralığının sona ermesinden 13 ms sonra UX başlamış. Sonraki maç onayının başlangıcından 859 ms sonra normal duruş kaydedilmiş. Bu arada UX 93,627 saniye açık kalmış. Günlük hangi ekranın görüntülendiğini veya açma isteğini kimin gönderdiğini doğrulamıyor.

**Doğrulama** · Oto UX Kapat açıkken maç sonu, lobiye dönüş ve sonraki onay ayrı izlenmeli. Elle açılmış mağaza korunmalı. Takdir işlemi ve maç sonu verileri kaybedilmemeli.

## 3. Maç sonu istatistikleri sıfır

Unslop maç sonu tablosundaki değerler sıfır görünüyor. Gerçek maç değerleri ve hangi alanların eksik olduğu bilinmiyor.

**Doğrulama** · İlk veri ile daha sonra tamamlanan istatistikleri karşılaştır. Eksik değer ile gerçek sıfır ayırt edilmeli. Maç sonu verisi hazır olduğunda tablo güncellenmeli.

## 4. Erken UX kapanışından sonra açılış logosu ekranda kalıyor

Akşam testinde Unslop Friends, LoL'den önce açıldı. Otomatik UX kapanışından sonra büyük League of Legends açılış logosu birkaç dakika ekranda kaldı. PID 4056 günlüğünde UX 20,835 saniyede durdu. UX yükleme tamamlandı kaydı bulunmadı. Unslop, UX durumu bilinmiyorken de giriş ve yama kontrolleri geçerse otomatik kapanışı deneyebiliyor.

**İkinci gözlem** · Aynı League oturumunda UX yeniden açıldı ve günlükte yüklemenin tamamlandığı görüldü. Ardından UX kapandığında yeni görüntüde logo görünmedi. Bu gözlem yeniden açılış için geçerli. Temiz açılışta otomatik kapanış davranışı henüz doğrulanmadı.
