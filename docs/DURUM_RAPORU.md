# TuxMaid — Dürüst durum raporu

## Güncel durum — 9 Aralık 2026: son aday `fd5c3a4`

**Karar: BETA ADAYI, GitHub'da ön sürüm olarak yayımlandı; BETA READY değil** (insan kabulü
kontrol listesine işlenmedi). Sahibin onayıyla `v0.1.0-beta.2` etiketi
`fd5c3a44dd98054b72f1b00089ee4d41f79ecf5a` üzerinde; ön sürümde altı dosya ve `SHA256SUMS` var
(RPM, GitHub `~` kabul etmediği için `tuxmaid-0.1.0.beta.2-1.fc45.x86_64.rpm` adıyla; baytları
aynı). Sağlama toplamları [BETA2_CANDIDATE_REPORT](BETA2_CANDIDATE_REPORT.md).
586 test geçti, 0 hata; CI 48277835176 yeşil (`cargo deny` dahil); tam matris her adımda ilk
denemede geçti. Ajan geçişleri (insan kabulü değil): `b151355` üzerinde tam geçiş, `fd5c3a4`
üzerinde değişenlerin yeniden kontrolü; güvenlik kusuru yok, `MUST NOT CHANGE` hiç çıkmadı. Orca
başlatıldı ama konuşma gözlemlenemedi (doğrulanmadı). Açık kalanlar KNOWN_LIMITATIONS'ta: GNOME
başlık yazısı (sahibin kararı), KDE %100'de büyütülmüş pencereyi küçültünce panelin altına
uzanması, küçük görsel notlar.

### 0.1.0-beta.2 son düzeltmeleri

Sahibin kararıyla (yalnızca fareyle yetkilendirme kabul edilmez; kalan arayüz kusurları yayından
önce düzeltilir) `d24853b`'den sonra şunlar düzeltildi: klavyeyle yetkilendirme (Boşluk, yalnızca
odaktaki ve hazır düğmede yeni bir basışla; Enter asla), Akıllı Temizlik'in sonuç satırı ve
seçimi, iptal edilen parola penceresinden sonra korunan hosts taslağı, sayfa başına kalan
uyarılar, Geçmiş'in kendiliğinden yenilenmesi ve Türkçe işlem adları, kaydırma çubuğu, açık
temada İptal kenarı, KDE'de büyütülmüş pencerenin küçültülmesi. Ayrıntı: CHANGELOG. Son adayın
commit'i, sağlama toplamları ve doğrulama sonuçları derlemeden sonra
[BETA2_CANDIDATE_REPORT](BETA2_CANDIDATE_REPORT.md) dosyasına yazılır. GNOME başlık yazısı
düzeltilmedi (gerekçe KNOWN_LIMITATIONS'ta).

### Önceki aday `d24853b`

Son aday **`d24853b`** (CI 48196850910 yeşil, `cargo deny` dahil), sürüm **0.1.0-beta.2**.
`v0.1.0-beta.1` etiketi 937c0ac üzerinde duruyor; yayımlanmadı. beta.2 için etiket, sürüm ya da
yükleme yok. Ayrıntılı rapor: [BETA2_CANDIDATE_REPORT](BETA2_CANDIDATE_REPORT.md).

- **Karar: BETA ADAYI, henüz BETA READY değil.** Kalan tek engel insan kabulü.
- **Düzeltilenler:** ilk ajan geçişinin (937c0ac) bulduğu dokuz kusur ve ikinci geçişin (c54300c)
  bulduğu kalanlar: küçük ekranda pencere büyütülmüş açılıyor; Geçmiş "Geri yüklendi" diyor, her
  işlemi bir kez sayıyor (temizlikler dahil) ve gerçek geri kazanılan alanı topluyor; servis ve
  paket mesajları temiz; temizlik olmayan incelemelerde temizlik dili ve "0 B" yok; İptal'de odak
  çerçevesi var; Türkçe metinler tutarlı ("Çöp Kutusu", "Seçimi Kaldır"); her sayfa kendi kaydırma
  konumunu, her yeni inceleme en üstten başlıyor; bildirimler kendi sayfasında kalıyor.
- **Bu adayda çalıştırılanlar:** fmt, clippy, sürüm derlemesi; 554 test geçti, 0 hata, 37
  atlanan; CI; atlanan testlerin gerçek kaynakla çalıştırılması; yalıtılmış, dosya sistemi,
  snapshot ve servis VM'leri; 4 masaüstü VM'i; 8/8 paket yaşam döngüsü; 7 dağıtım konteyneri;
  Zypper; 4 düzen VM'i; iki kabul VM'inin öz denetimi; performans. Hepsi ilk denemede geçti.
- **Üçüncü ajan geçişi (insan kabulü değil):** iki taze VM'de her satır geçti; Geçmiş'in sayısı
  ve toplamı ajanların kendi kayıtlarıyla aynı (Ubuntu 16 / 4,5 MB, KDE 15 / 4,5 MB).
  `MUST NOT CHANGE` hiç çıkmadı. Veriye dokunmayan küçük açık noktalar
  [KNOWN_LIMITATIONS](KNOWN_LIMITATIONS.md) "Interface" bölümünde.
- **Bilinen, düzeltilmemiş:** Ubuntu test paketlerinin adları rolleriyle ters
  (`tuxmaid-vm-dependent` kaldırılabilen, `tuxmaid-vm-leaf` gerekli olan); KDE imajında ekran
  ayarları sayfası yok (ölçek `kscreen-doctor` ile değiştirilir).
- **Senin yapman gerekenler:** kabul listesini VM'lerde uygulamak (rehber
  [KABUL_REHBERI](KABUL_REHBERI.md); VM diskleri silindi, `start` tazelerini kurar); GitHub'da özel
  güvenlik bildirimini açmak; `v0.1.0-beta.2` etiketine ve yayına açıkça onay vermek.

## Önceki durum — 8 Aralık 2026 (yayın hazırlığı, aday `937c0ac`)

Son aday **`937c0ac`** (CI 48006831533 yeşil, `cargo deny` dahil). `3c067e1`'e göre yalnızca
paketleme değişti: bakımcı adresi her paket biçiminde `DevOpen.io <contact@devopen.io>`, Arch
paketinin `packager` alanı da bu. Uygulama kodu ve bağımlılıklar aynı. Ayrıntılı rapor:
[FINAL_RELEASE_PREP](FINAL_RELEASE_PREP.md).

- **Karar: BETA ADAYI, henüz BETA READY değil.** Kalan tek engel insan kabulü.
- **Ajan geçişi (insan kabulü değil):** kabul listesi iki VM'de ajanlarla yürütüldü
  ([AGENT_ACCEPTANCE_PASS](AGENT_ACCEPTANCE_PASS.md)). Veri güvenliğinde hata yok; GNOME %125'te
  pencere ekrandan taşıyor, geri yüklenen öğe "Çöp Boşaltıldı" görünüyor, Geçmiş çift sayıyor,
  Servis bildiriminde ham D-Bus çıktısı var, incelemede klavye odağı görünmüyor, Türkçe metinlerde
  tutarsızlıklar var.
- **Bu adayda çalıştırılanlar:** fmt, clippy, sürüm derlemesi; 542 test geçti, 0 hata, 37 atlanan;
  CI; beş paket biçiminin yeniden derlenmesi; 8/8 paket yaşam döngüsü; paketlerdeki bakımcı
  bilgisinin paketlerin içinden okunması; dpkg, rpm ve pacman sürüm sırası; iki kabul VM'inin öz
  denetimi (ikisi de `commit=937c0ac…` ve doğru sağlama toplamını yazıyor).
- **Yeniden kullanılanlar (kod değişmediği için):** dağıtım konteynerleri, masaüstü, dosya
  sistemi, snapshot, servis, Zypper ve küçük ekran VM'leri, performans: `3c067e1` sonuçları.
- **Senin yapman gerekenler:** kabul listesini VM'lerde uygulamak (rehber
  [KABUL_REHBERI](KABUL_REHBERI.md)); GitHub'da özel güvenlik bildirimini açmak; yayına açıkça
  onay vermek (o zamana kadar etiket, sürüm ya da yükleme yok).

## Önceki durum — 8 Aralık 2026 (beta öncesi son düzeltmeler, aday `3c067e1`)

Son kod adayı **`3c067e1`** (CI 47963678523 yeşil, `cargo deny` dahil). Sürüm 0.1.0-beta.1 olarak
kaldı. Hiçbir sürüm, etiket ya da paket yayımlanmadı. Ayrıntılı rapor:
[PRE_BETA_POLISH_REPORT](PRE_BETA_POLISH_REPORT.md).

- **Karar: BETA ADAYI, henüz BETA READY değil.** Kalan tek engel insan kabulü.
- **Düzeltilenler:**
  - Küçük ve ölçeklenmiş ekranlar: pencere ekrana sığdırılarak açılıyor, çok küçük ekranda
    büyütülmüş açılıyor; asgari boyut 560×290; sayfalar 540 noktaya kadar düzen koruyor, altında
    kayıyor; dar pencerede kenar çubuğu simgeli; inceleme penceresinin uyarıları ve düğmeleri
    her zaman ekranda. Dört masaüstünde 78 ayarda doğrulandı
    ([SMALL_SCREEN_VERIFICATION](SMALL_SCREEN_VERIFICATION.md)).
  - Kısmi sonuçtaki "0 korundu" yazısı kaldırıldı.
  - İnceleme hazırlığı arka planda, iptal edilebilir (500 000 girdi arayüzü ~0,35 sn
    donduruyordu).
  - Paketler hangi commit'ten derlendiklerini kaydediyor; VM'ler bunu paket sağlama toplamıyla
    yazıyor.
- **Testler (`3c067e1`):** 541 geçti, 0 hata, 37 atlanan (36'sı çalıştırıldı; SMART öz testi
  hariç). Yedi dağıtım konteyneri (Leap dahil), 8/8 paket, dört masaüstü VM'i, dosya sistemi,
  snapshot, servis ve Zypper VM'leri, iki kabul VM'i: hepsi geçti.
- **Ortamlar:** Ubuntu 24.04 GNOME (Wayland, X11), Fedora 45 GNOME, Arch + KDE Plasma **BETA
  ADAYI**; CachyOS, Ubuntu 22.04, Debian 12, openSUSE Tumbleweed ve Leap 15.6 **ALPHA READY**.
- **Senin yapman gerekenler:** kabul listesini VM'de uygulamak
  (`scripts/acceptance-vm.sh start ubuntu-24.04`, rehber [KABUL_REHBERI](KABUL_REHBERI.md));
  GitHub'da özel güvenlik bildirimini açmak; yayından önce geçici bakımcı adresini değiştirmek.

## Güncel durum — 7 Aralık 2026 (Faz 5, ilk beta adayı 0.1.0-beta.1)

Repo: `github.com/TalhaAksoy/TuxMaid` (**public**, dal `main`). Son kod adayı: `ae36fce` (CI
47809226848 yeşil). Hiçbir sürüm, etiket ya da paket yayımlanmadı. Ayrıntılı rapor:
[PHASE5_FINAL_REPORT](PHASE5_FINAL_REPORT.md).

- **Karar: BETA ADAYI, henüz BETA READY değil.** Dört ortamda bütün otomatik kriterler sağlandı:
  - Ubuntu 24.04 GNOME (Wayland ve X11);
  - Fedora 45 GNOME (Wayland, SELinux);
  - Arch Linux + KDE Plasma 6.8.4 (Wayland).
- **Kalan tek engel insan kabulü.** Hazırlanmış kabul VM'inde
  [elle kabul listesi](MANUAL_ACCEPTANCE_CHECKLIST.md) uygulanmalı; rehber
  [KABUL_REHBERI](KABUL_REHBERI.md).
- **Diğer ortamlar:**
  - CachyOS (yalnızca Arch + Plasma VM'i ile temsil edildi), Ubuntu 22.04, Debian 12 ve openSUSE
    Tumbleweed **ALPHA READY**.
  - openSUSE Leap 15.6 bu adayda çalıştırılamadı, çünkü paket depoları yanıt vermedi. Bu yüzden
    **TEST EDİLMEDİ**.
- **S6 düzeltildi:** Kalıcı klasör silme artık yalnızca incelemede kaydedilen girdileri siliyor.
  Sonradan eklenen ya da değişen dosyalar korunuyor ve sonuç "kısmen tamamlandı" olarak
  bildiriliyor. Düzeltmeden önce sorun yeniden üretildi: 5 senaryonun 5'inde veri kaybı vardı.
- **Faz 5'te bulunup düzeltilen diğer hatalar:**
  - openSUSE'de `pkexec` gelmiyordu; RPM artık `/usr/bin/pkexec` istiyor.
  - Zypper'da paket imzası kapalı olan bir depo etkinleştirilebiliyordu; artık reddediliyor.
  - Aynı saniyede iki yedek dosyası aynı adı alabiliyordu.
  - Çöp Kutusu meta verisi silinemeyince işlem "başarısız" sayılıyordu; artık "kısmen
    tamamlandı" olarak bildiriliyor.
  - İşlem Geçmişi kısmi sonucu "atlandı" gösteriyordu.
  - Silme sırasında başka bir program bir dosyayı kaldırınca bütün öğe "başarısız"
    sayılıyordu; artık o dosya ağaçtan çıkmış kabul ediliyor.
  - `serde_json` için aynı gün iki güvenlik bildirimi yayımlandı; 1.0.157'ye yükseltildi.
  - Kabul listesi ve test verilerinde hatalar vardı.
- **Doğrulanamayanlar:**
  - SMART öz testi çalıştırılmadı (onay gerekiyor);
  - harici GPU'nun uykuda kaldığı gözlenmedi;
  - Orca ve Wayland'da kesirli ölçekleme denenmedi;
  - %150 ölçekte küçük ekranlarda pencere ekrana sığmıyor (belgelendi, beta sonrası).
- **Senin yapman gereken:**
  1. Kabul listesini uygulamak.
  2. GitHub'da "private vulnerability reporting" ayarını açmak. Şu an kapalı ve güvenlik
     bildirimleri oraya yönlendiriliyor.

## Önceki durum — 7 Aralık 2026 (Faz 4, beta adayı; tarihsel)

Sürüm 0.1.0 (tarihsel) · Repo: `github.com/TalhaAksoy/TuxMaid` (**public**, dal `main`) · Son kod adayı:
`358300b`. Hiçbir sürüm, etiket ya da paket yayımlanmadı.

- **Karar: BETA ADAYI — henüz BETA READY değil.** Ubuntu 24.04 GNOME (Wayland ve X11) ve Fedora 45
  GNOME (Wayland, SELinux enforcing) üzerinde bütün otomatik kriterler sağlandı. Eksik olan tek
  şey bir insanın gerçek masaüstünde yapacağı kontroller:
  [elle kabul listesi](MANUAL_ACCEPTANCE_CHECKLIST.md), pencere boyutlandırma, kesirli ölçekleme
  ve klavyeyle gezinme. CachyOS KDE, Arch, Ubuntu 22.04, Debian 12 ve openSUSE **ALPHA READY**.
- **Testler (358300b):** 499 geçti, 0 başarısız, 35 atlanan. Atlanan 35 testin 34'ü bu commit'te
  çalıştırıldı ve geçti. SMART self-test gerçek diske dokunduğu için çalıştırılmadı.
- **Dağıtımlar:** 7 dağıtımın tamamında derleme, testler ve gerçek paket veritabanı okuması geçti.
- **Paketler:** Arch, deb, rpm, AppImage ve tar.gz derlendi. 8 kurulum, yükseltme ve kaldırma
  senaryosunun 8'i de geçti. SHA-256 değerleri
  [PACKAGING_VERIFICATION](PACKAGING_VERIFICATION.md) belgesinde.
- **Masaüstü VM'leri:** GNOME'un kendi polkit penceresiyle bütün senaryolar geçti: iptal, yanlış
  parola, doğru parola, yönetici kuralıyla red ve servis değişikliği.
- **Güvenlik:** [FINAL_SECURITY_AUDIT](FINAL_SECURITY_AUDIT.md) belgesinde açık kritik ya da
  yüksek bulgu yok. Orta önemdeki S1 yarış hatası düzeltildi. Bilinen sınırlar
  [KNOWN_LIMITATIONS](KNOWN_LIMITATIONS.md) belgesinde.
- **Performans:** 90 dakikalık izlemede bellek 81 MiB'de sabit kaldı, CPU %0,31.

Aşağıdaki bölümler 6 Aralık tarihli **eski** rapordur ve o günün durumunu anlatır.

---

## 6 Aralık 2026 raporu (tarihsel)

Tarih: 6 Aralık 2026 · Sürüm: 0.1.0-dev · O zamanki repo durumu: private

Bu rapor, iş tanımındaki hedeflerle bugün gerçekten çalışan ve doğrulanan şeyleri ayırır. Bir
şey "doğrulandı" diye geçiyorsa gerçek bir sistemde çalıştırıldı ya da otomatik testle kanıtlandı.
Öyle değilse açıkça yazılmıştır.

## Kısa özet

- **Hazırlık durumu: NOT READY.**
  - Uygulama çalışıyor ve günlük kullanımda zarar vermeyecek şekilde tasarlandı.
  - Ancak paket yönetimi, hosts düzenleyici, Btrfs ve snapshot modülü, dağıtım paketleri ve diğer
    dağıtımlarda deneme yok.
  - Silme ve geri yükleme arayüzden elle hiç denenmedi; yalnızca otomatik testlerle doğrulandı.
- **Kod:** Yaklaşık 46.600 satır Rust. Bunun ~12.400 satırı entegrasyon testi; birim testler
  kaynak dosyaların içinde.
- **Testler:** 408 test geçiyor, 0 başarısız, 0 atlanan. `cargo fmt` ve
  `clippy --all-targets -D warnings` temiz.
- **CI (GitHub Actions):** ext4 düzeltmesini içeren commit'te (`82b59c2`) üç iş de geçti: Ubuntu
  24.04, Ubuntu 22.04 ve bağımlılık/lisans denetimi. Daha önceki iki çalıştırma gerçek hatalar
  yüzünden başarısız oldu; bunlar aşağıda anlatılıyor.
- **Bu makinedeki ölçümler (ASUS ROG Strix G614JV, CachyOS, KDE Wayland, Btrfs):**

| Ölçüm | Hedef | Sonuç |
|---|---|---|
| Açılıştan ilk kareye | 2 saniyenin altında | 0,17–0,25 sn |
| Boştaki CPU (izleme ekranları kapalıyken) | %1'in altında | %0,07 |
| Bellek (RSS) | 150 MiB'ın altında | 79–83 MiB |

## Ne yapıldı

### Faz 0 — Analiz (tamam)

- `docs/analysis/PHASE0_ANALYSIS.md` yazıldı. İçinde şunlar var:
  - MacMaid (`1af5b90d`, 0.24.0) ve iki Stacer reposunun commit kimlikleri,
  - lisans analizi,
  - macOS'a bağlı her parçanın listesi ve Linux karşılığı.
- MacMaid kopyasına (`MacMaid/` klasörü) hiç dokunulmadı; `git status` her kontrolde boş çıktı.
- Stacer'dan tek satır kod alınmadı. Yalnızca özellik listesi referans olarak kullanıldı.

### Faz 1 — Linux temeli (tamam)

- **Yapı:** Üç crate'lik çalışma alanı. `tuxmaid-linux` sistemden okuma yapan sağlayıcıları,
  `tuxmaid-core` güvenlik ve işlem mantığını, `tuxmaid-gui` arayüzü içeriyor.
- **Lisans:** MIT; MacMaid'in telif satırı korundu.
- **macOS bağımlılıkları kaldırıldı:** objc2, plist, `renameatx_np`, Homebrew, Time Machine.
- **Dosya işlemleri:**
  - Taşımalar `renameat2(RENAME_NOREPLACE)` ile yapılıyor; hedefte dosya varsa üzerine yazılmıyor.
  - Çöp Kutusu freedesktop standardına uyuyor: önce `.trashinfo` kaydı `O_EXCL` ile ayrılıyor,
    başka diskteki öğeler o diskin kendi `.Trash-$uid` klasörüne gidiyor.
- **Klasör konumları:** Ayarlar, kayıtlar, önbellekler ve kullanıcı klasörleri XDG standardından
  okunuyor. Türkçe "İndirilenler" gibi yerelleştirilmiş klasör adları da tanınıyor.
- **Komut çalıştırma:** Hiçbir yerde kabuk (shell) kullanılmıyor. Programlar sabit sistem
  klasörlerinden mutlak yolla çağrılıyor, ortam değişkenleri temizleniyor, zaman aşımı ve çıktı
  sınırı var.
- **Süreç sonlandırma:** pidfd ile ve PID + başlangıç zamanı kontrol edilerek yapılıyor. Böylece
  aynı PID'yi yeniden alan başka bir süreç yanlışlıkla sonlandırılmıyor.
- **GPU sorunu ve çözümü:** eframe'in varsayılan ayarı bu hibrit dizüstünde NVIDIA kartını
  açıyordu. Artık uygulama kendi çizimi için o kartı kullanmıyor; bu süreç ayrıntılarından
  (`/proc`) kontrol edilerek doğrulandı.
- **Paketleme:** .desktop ve AppStream dosyaları, simgeler, kullanıcıya özel kurulum/kaldırma
  betikleri, sha256'lı arşiv betiği ve CI eklendi. Betikler geçici bir klasörde denendi.

### Faz 2 — Güvenli bakım (büyük ölçüde tamam)

- **Taşınan özellikler:** Akıllı Temizlik, Proje Temizliği, Geliştirici Alanı, Depolama Haritası,
  Kopya Dosyalar, Büyük/Eski Dosyalar, Akıllı İndirmeler, Tarayıcı Gizliliği ve İşlem Geçmişi/Geri
  Yükleme. Hepsi Linux kurallarına göre uyarlandı.
- **Akıllı Temizlik'in kapsadıkları:** XDG önbellekleri, küçük resimler, AUR yardımcı
  önbellekleri, tarayıcı önbellekleri, eski yükleyici paketleri, Apport çökme raporları, hiçbir
  sürecin kullanmadığı eski geçici dosyalar ve Çöp Kutusu (her öğe tek tek inceleniyor).
- **Henüz yok:**
  - Docker/Podman derleme önbellekleri,
  - journald günlük temizliği (yetki gerektiriyor),
  - Proje Temizliği için ek dil ve araç işaretleri.

### Faz 3 — İzleme (büyük ölçüde tamam)

- **Pano:** Dağıtım, çekirdek, oturum, çalışma süresi, CPU, bellek/takas/zram, GPU'lar, diskler,
  ağ, pil, temizlenebilir alan ve ölçülmüş değerlerden türetilen sağlık uyarıları.
- **Sistem İzleyici:** Çekirdek başına CPU, bellek, ağ, disk G/Ç ve GPU. Geçmiş sınırlı tutuluyor
  (seri başına 120 nokta); yenileme 1/2/5 saniye seçilebiliyor ve duraklatılabiliyor.
- **Donanım ve Sağlık:** DMI, CPU, bellek, GPU'lar, diskler, pil yıpranması, sıcaklık
  algılayıcıları ve UDisks2 üzerinden SMART.
  - SMART için root gerekmiyor. Bu makinedeki iki gerçek NVMe diskte doğrulandı.
- **Henüz yok:** süreç ağacı, süreç başına CPU geçmişi, SMART kendi kendine testi.

### Faz 4 — Sistem yönetimi (kısmen)

- **Servisler:** Sistem ve kullanıcı servisleri, zamanlayıcılar, bağımlılıklar ve günlükler
  listeleniyor. Başlat, durdur, yeniden başlat, etkinleştir ve devre dışı bırak işlemleri inceleme
  (review) ekranından geçiyor.
  - Temel servisler (dbus, logind, pipewire vb.) reddediliyor.
  - Ağ, oturum açma, ekran, depolama ve önyüklemeyi etkileyebilecek servisler için sonucu açıkça
    yazan ayrı bir onay gerekiyor.
- **Başlangıç Uygulamaları:** Sistem girdileri hiç düzenlenmiyor; kişisel bir `Hidden=true`
  girdisiyle kapatılıyor. Kendi girdileriniz açılıp kapatılabiliyor, Çöp Kutusu'na taşınabiliyor
  (geri yüklenebilir) ve yeni girdi eklenebiliyor. Dosyalar atomik yazılıyor.
- **Henüz yok:** paket yönetimi (pacman/APT/DNF/Zypper/Flatpak/Snap), hosts düzenleyici, depo
  yönetimi.

### Faz 5–6

- Başlanmadı: Btrfs ve snapshot modülü, Snapper/Timeshift entegrasyonu, PKGBUILD/AppImage/DEB/RPM
  paketleri, VM'lerde dağıtım testleri, erişilebilirlik denetimi.

## Artılar

1. **Güvenlik modeli korundu ve bazı yerlerde güçlendi.**
   - MacMaid'in "keşfet → doğrula → incele → onayla → yeniden doğrula → uygula → denetim kaydı"
     zinciri Linux'ta aynen çalışıyor.
   - Her değişiklik tek kullanımlık, 5 dakikalık ve plana bağlı bir yetki belirteciyle yapılıyor.
2. **Testler gerçek hataları yakaladı ve hepsi düzeltildi.**
   - MacMaid testlerini Linux'a taşırken 6 gerçek hata bulundu. Örneğin `$HOME` dışındaki
     İndirilenler klasöründe parola kasası dosyası (`.kdbx`) temizlenebiliyordu; ayrıca `/tmp`
     altında her derinlikteki yol silme kontrolünden geçiyordu.
   - CI, ext4'te inode numarasının yeniden kullanılmasından doğan bir geri yükleme açığını buldu.
     Düzeltildi ve ext4 kullanan CI'da doğrulandı.
3. **Test düzeneği gerçek ev klasörüne dokunamıyor.** `HOME` ve dört XDG klasörü her silme testinde
   geçici bir klasöre sabitleniyor. Bu düzenek MacMaid'de yalnızca `HOME`'u izole ediyordu.
4. **Uydurma veri yok.** Donanımın bildirmediği değer "yok/bildirilmiyor" olarak gösteriliyor.
   Tek bir sağlık yüzdesi uydurulmuyor; NVMe "kullanım yüzdesi" üretici tahmini olarak
   etiketleniyor.
5. **Hafif.** Açılış ~0,2 sn, boşta %0,07 CPU, ~80 MiB bellek. İzleme yalnızca ilgili sekme
   açıkken yapılıyor; bir GPU boştaysa o GPU'nun sorgulanması seyrekleşiyor.
6. **MacMaid'in görünümü korundu.** Pure tasarım dili aynı, simgeler merkezi, açık/koyu tema ve
   Türkçe/İngilizce destekli. GUI kaynak kodunu tarayan bir test, Türkçe karşılığı eksik metin
   kalırsa başarısız oluyor.
7. **Gerçek sistem doğrulamaları yapıldı.** Örnekler:
   - systemd D-Bus yolu geçici bir kullanıcı servisiyle uçtan uca çalıştırıldı.
   - SMART verisi gerçek disklerden okundu.
   - Tüm sekmelerin ekran görüntüsü gerçek veriyle alındı.

## Eksiler ve riskler (dürüstçe)

1. **Silme yolu arayüzden elle denenmedi.** Tara → incele → uygula → geri yükle akışı yalnızca
   geçici klasörlerde çalışan otomatik testlerle doğrulandı. Gerçek bir sürümden önce bu akışın
   tek kullanımlık bir hesapta veya VM'de elle denenmesi gerekiyor.
2. **Sistem servisi işlemleri doğrulanmadı.** Kod, polkit'in kimlik doğrulama penceresini
   tetikleyecek şekilde yazıldı, ama hiçbir sistem servisi gerçekten başlatılıp durdurulmadı.
3. **SATA/ATA SMART yolu doğrulanmadı.** Elde SATA disk yok; ayrıştırıcı belgelenen alan adlarına
   göre yazıldı.
4. **"GPU'yu uyandırmaz" iddiası kısmen doğrulandı.**
   - Uykudaki bir GPU'nun hiç sorgulanmadığı yalnızca test verisiyle kanıtlandı.
   - Bu makinedeki NVIDIA kartı başka bir program tarafından sürekli açık tutulduğu için, uykuya
     geçme durumu gerçekte gözlemlenemedi.
5. **Yalnızca tek bir ortamda elle denendi:** CachyOS + KDE + Wayland. X11, GNOME, Fedora,
   Debian, Mint ve openSUSE denenmedi. Ubuntu yalnızca CI'da, ekransız olarak derlenip test edildi.
6. **Bilinen bağımlılık uyarısı.** `quick-xml` 0.30'un iki güvenlik uyarısı var. Bu paket eframe 0.31
   → AccessKit (erişilebilirlik) zinciriyle geliyor ve eframe yükseltilmeden düzelmiyor;
   `deny.toml`'da gerekçesiyle istisna olarak tutuluyor. eframe yükseltmesi ayrı bir iş.
7. **CI'da atlanan testler.** systemd testleri CI kapsayıcılarında kullanıcı oturumu olmadığı için
   kendi kendini atlıyor. Gerçekten çalıştıklarını yalnızca bu makinede
   `TUXMAID_REQUIRE_USER_MANAGER=1` ile kanıtladım.
8. **Arayüzdeki küçük eksikler.**
   - Uzun listeler sanallaştırılmış; ancak süreç tablosu ve bazı görünümler MacMaid'den geldiği
     gibi duruyor.
   - Servis listesinin ayrıntı paneli dar pencerede sıkışabiliyor.
   - Donanım sayfasındaki SMART bölümü ekran görüntüsünde kaydırma alanının altında kaldığı için
     görsel olarak kontrol edilmedi; verisi testlerle doğrulandı.
9. **Kullanılan araçlar ve sınırlar.**
   - D-Bus için `busctl` (systemd'nin kendi aracı) kullanıldı, zbus kütüphanesi değil. Bu fazladan
     bağımlılık getirmiyor ama systemd olmayan sistemlerde bu yol yok. O durumda arayüz bunu açıkça
     "kullanılamıyor" olarak gösteriyor.
   - `cargo deny` bu makinede kurulu değil (izinsiz araç kurmadım); yalnızca CI'da çalışıyor.
10. **Repo meta verisi.** Belgelerde proje adresi iş tanımına uygun olarak hâlâ
    `DevOpen-io/TuxMaid` geçiyor, oysa repo şu an `TalhaAksoy/TuxMaid` altında. Taşınma kararı
    sizde.

## Sıradaki işler (öneri sırası)

1. Silme akışının tek kullanımlık bir hesapta/VM'de elle denenmesi ve kaydının bu rapora eklenmesi.
2. Paket yönetimi:
   - Önce salt okunur listeleme. Test verisi gerçek çıktılardan alınacak: bu makinede pacman ve
     Flatpak, Docker kapsayıcılarında APT/DNF/Zypper.
   - Sonra kaldırma. İnceleme planı paket yöneticisinin kendi deneme çalıştırmasından (dry-run)
     üretilecek ve yalnızca dar kapsamlı bir yardımcı üzerinden yapılacak. Bu makinede gerçek
     kaldırma yalnızca sizin onayınızla denenecek.
3. Hosts düzenleyici: doğrulama, yedek, atomik yazma ve yetkili yardımcı.
4. Süreç ağacı ve SMART kendi kendine testi.
5. Btrfs ve snapshot modülü (yalnızca okuma + incelemeli oluşturma/silme; rollback yok).
6. Paketleme (PKGBUILD, AppImage, DEB, RPM), eframe yükseltmesi, X11/GNOME ve VM matrisi.

## Kanıtların yeri

| Ne | Nerede |
|---|---|
| Test sonuçları ve kapsamı | `docs/TEST_REPORT.md` |
| Performans ölçümleri | `docs/PERFORMANCE.md` |
| Özellik uyumu (Stacer + MacMaid) | `docs/FEATURE_PARITY.md` |
| Uyumluluk matrisi | `docs/COMPATIBILITY.md` |
| Güvenlik modeli | `SECURITY.md`, `FALLBACK_POLICY.md` |
| Commit geçmişi | GitHub, `main` dalı |
| CI çalıştırmaları | GitHub Actions |
| Ekran görüntüleri (repoda değil; seri numarası ve ana makine adı içerdiği için) | `build/ui-captures/` |
