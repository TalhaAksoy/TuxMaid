# TuxMaid elle kabul rehberi (0.1.0-beta.2 adayı)

Bu rehber, beta adayını **bir insanın gerçek pencerede** denemesi içindir. Otomatik testler bunu
yerine getiremez. Adımlar yalnızca atılabilir (silinip yeniden kurulabilen) bir sanal makinede
yapılır; kendi bilgisayarınızdaki dosyalara, servislere ya da paketlere hiçbir adım dokunmaz.
Tam adım listesi ve sonuç tablosu [MANUAL_ACCEPTANCE_CHECKLIST](MANUAL_ACCEPTANCE_CHECKLIST.md)
dosyasındadır.

## 1. Test ortamını başlatma

Bu adayın VM imajları ve paketleri `build/` altında hazır (paketlerin hangi commit'ten
derlendiği `build/packages/BUILD-INFO` dosyasındadır). Depo klasöründe tek komut yeterli:

```sh
scripts/acceptance-vm.sh start ubuntu-24.04        # GNOME (Wayland)
scripts/acceptance-vm.sh start archlinux-kde       # KDE Plasma (Wayland)
```

X11 oturumu için komutun sonuna `x11` ekleyin. Paketleri ya da imajları sıfırdan hazırlamak
gerekirse önce `scripts/build-packages.sh`, sonra `scripts/test-vm-desktop.sh <dağıtım> wayland`
çalıştırılır.

- **Ekran:**
  - QEMU'da pencere desteği varsa bir pencere açılır.
  - Bu bilgisayardaki QEMU'da yok. VM ekranı yalnızca bu makinede `127.0.0.1:5905` adresinden VNC
    ile açılır; KRDC ya da TigerVNC gibi bir görüntüleyiciyle bağlanın.
  - Pencere isterseniz QEMU'nun GTK ekranını kurun (Arch: `qemu-ui-gtk`). Ne kuracağınız sizin
    kararınız; betik bilgisayarınıza hiçbir şey kurmaz.
- **Ekran boyutu:** VM ekranı 1280×800'dür (küçük bir dizüstü ekranı). GNOME bu boyutta %125 ve
  %150'yi, KDE her ölçeği sunar; küçük ekran adımları ek ayar gerektirmez. Başka bir boyut için
  komutun önüne örneğin `RESOLUTION=1920x1080` yazın (GNOME 1366×768'de yalnızca %100 sunar).
- **Hangi derleme:** Belgelerdeki commit'e değil, **kurulu uygulamaya** bakın:
  1. VM'de bir terminalde `tuxmaid-accept-verify` çalıştırın. İlk `build:` satırı kurulu paketin
     derlendiği commit'i (`commit=`), paket dosyasının adını ve sağlama toplamını (`sha256=`)
     gösterir.
  2. `commit=` değeri depodaki `build/packages/BUILD-INFO` dosyasındakiyle, `sha256=` değeri
     `build/packages/SHA256SUMS` içindeki aynı paket satırıyla birebir aynı olmalı.
  3. Kontrol listesinin imza tablosuna bu iki değeri olduğu gibi yazın. Bu adayın değerleri
     derlemeden sonra [BETA2_CANDIDATE_REPORT](BETA2_CANDIDATE_REPORT.md) dosyasına da yazılır.

  `start` ile açılan VM diski kapatılınca saklanır ve aynı sürümdeki yeni bir paketi yeniden
  kurmaz; daha önceki bir adayla başlatılmış bir VM varsa önce
  `scripts/acceptance-vm.sh dispose <dağıtım>` çalıştırın.
- **Kullanıcı ve parola:** Sanal makine kendi kendine `tester` kullanıcısıyla oturum açar.
  Yönetici parolası **`tuxmaidvm`**'dir. Bu parola yalnızca bu sanal makineye aittir; kendi
  parolanızı asla girmeyin.
- **Klavye:** Birinci düzen ABD, ikincisi Türkçe (sizin makinenizdeki sırayla aynı). Parolayı ABD
  düzeninde yazın.
- **Test verileri:** İlk oturumda kendiliğinden oluşturulur. Başlangıç durumu
  `~/tuxmaid-acceptance/initial-state.txt` dosyasına yazılır.
- **Durdurma:** Sanal makineyi kendi menüsünden kapatın; GNOME bir onay sorabilir. Bir sonraki
  `start` kaldığınız yerden devam eder.

## 2. Hangi paket?

Sanal makine her açılışta deponun `build/packages` klasöründeki paketi kurar:

| Ortam | Paket |
|---|---|
| Ubuntu | `tuxmaid_0.1.0-beta.2_amd64.deb` |
| Arch/KDE | `tuxmaid-0.1.0beta2-1-x86_64.pkg.tar.zst` |

Başka bir şey kurmanız gerekmez. TuxMaid'i uygulama menüsünden açın.

## 3. Nereye tıklanır?

Sol menüdeki modüller (Ayarlar'dan dil Türkçe yapılabilir):

| Modül (EN / TR) | Ne yapılır |
|---|---|
| Smart Clean / Akıllı Temizlik | taratın; güvenli öğeler önceden seçili gelir, **yalnızca** `tuxmaid-accept-cache` seçili kalsın; incelemeyi açın |
| Project Purge / Proje Temizliği | `~/Projects` taranır, `demo-rust/target` seçilir |
| Duplicate Finder / Kopya Dosyalar | `~/Documents` taranır, `duplicate-copy.bin` seçilir |
| Large & Old Files / Büyük/Eski Dosyalar | `large-old.bin` seçilir |
| Smart Downloads / Akıllı İndirmeler | `accept-installer.deb` seçilir |
| Developer Storage / Geliştirici Alanı | pip önbelleği seçilir |
| Browser Privacy / Tarayıcı Gizliliği | Chromium `Default` önbelleği seçilir |
| History & Recovery / İşlem Geçmişi | yapılan işlemler ve **Çöp Kutusundan Geri Yükle** |
| Hosts / Hosts dosyası | satır ekleme, **Değişiklikleri incele** |
| Services / Servisler | `tuxmaid-fixture.service`: **Durdur** / **Başlat** |
| Startup Apps / Otomatik Başlatma | giriş ekle, kapat, aç, kaldır |
| Packages / Paketler | yaprak paketi kaldırma; **Önbellek temizliğini incele** |

Her silme işleminde sıra hep aynıdır:

1. Tarayın ve öğeyi seçin.
2. İnceleme penceresini açın.
3. Önce **İptal**'e basın ve hiçbir şeyin değişmediğini görün.
4. İncelemeyi yeniden açın ve onaylayın. Onay düğmesi kısa bir gecikmeden sonra etkinleşir; Enter
   tuşu hiçbir zaman onaylamaz.
5. Sonuç bildirimi sayfanın üstünde çıkar. Bildirim belirdikten sonra yarım saniye sayfadaki
   tıklamalar beklenir (sayfa kaymış olabilir); bir saniye bekleyip devam edin.

## 3a. Küçük ekran ve ölçekleme (D1–D2c)

1. GNOME'da VM'in **Ayarlar → Ekranlar** bölümünden ölçeği önce %125, sonra %150 yapın; GNOME
   her ölçekte değişikliği onaylamanızı ister. KDE VM'inde ekran ayarları sayfası yok; ölçeği bir
   terminalde verin: `kscreen-doctor output.Virtual-1.scale.1.25` (sonra `1.5`, `1.75`, en sonda
   `1`).
2. Her ölçekte TuxMaid'i kapatıp yeniden açın, bir kez de başka pencereler açıkken. Bu ekranda
   tasarlanan 1180×790 pencereye yer olmadığından pencere ekranı kaplayarak (büyütülmüş) açılmalı;
   başlık çubuğu görünmeli. Pencereyi küçültüp en küçük boyuta (640×290) getirdiğinizde hiçbir
   düğme yana kaymamalı; sayfa yalnızca aşağı kaymalı.
3. %150'de Akıllı Temizlik → **Seçilenleri incele**: inceleme penceresi ekrana sığmalı, liste kendi
   içinde kaymalı; Enter uyarısı, **İptal** ve **Yetkilendir ve Çalıştır** görünür kalmalı.
4. Üst çubuktaki "TuxMaid" yazısının solundaki düğme modül adlarını gizler ve gösterir. Dar
   pencerede yalnızca simgeler görünür; fareyle üzerine gelince modülün adı çıkar.
5. Büyük önbellek adımı (D2c) için VM terminalindeki komutlar kontrol listesinde yazılıdır (dolu
   dosyalar oluşturur; boş dosyalar 0 bayt sayıldığı için listede çıkmaz). Önbellek boşaltma
   komutundan sonra "İnceleme hazırlanıyor…" penceresi görünmeli ve **İptal** ile kapanmalıdır.
   Hazırlık 150 ms'den kısa sürerse pencere hiç görünmez; bu da doğru davranıştır.
6. Yalnızca klavye (D4, D4a): Tab ile gezerken odaklanan her denetim bir çerçeveyle görünmeli
   ve gerekirse görünür alana kaymalıdır; bildirimlerdeki **Kapat** ve "Tümünü temizle"
   bağlantısı dahil. İnceleme açıldığında odak **İptal**'dedir. Tab ile **Yetkilendir ve
   Çalıştır**'a geçin: düğmenin çevresinde çerçeve görünmeli ve odak orada kalmalı.
   - **Enter** hiçbir şey yapmaz (onaylamaz, iptal de etmez).
   - **Boşluk** tuşuna bir kez basıp bırakmak onaylar. Bunu kontrol listesindeki iptal adımından
     sonra, yalnızca test verisi üzerinde yapın.
   - Boşluğu, düğmeye gelmeden önce basılı tutup Tab ile düğmeye geçerseniz, tuş tekrarlarken
     hiçbir şey olmamalı. Bırakıp yeniden basınca onaylar.
   - İnceleme açılır açılmaz (düğme henüz gri iken) basılı tutulan Boşluk da onaylamaz.
   - **Esc** her zaman iptal eder.

Bitince ölçeği %100'e geri alın.

## 4. Beklenen sonuçlar

Her satırın beklenen sonucu kontrol listesindedir. En önemlileri:

- **Kalıcı silme:** Akıllı Temizlik önbellekleri, küçük resimler, pip ve tarayıcı önbelleği geri
  alınamaz biçimde silinir. İnceleme penceresi bunu açıkça söyler.
- **Çöp Kutusuna taşıma:** Proje çıktıları, kopya dosya, büyük dosya ve eski indirme Çöp Kutusuna
  gider. İşlem Geçmişi'nden aynı baytlarla geri yüklenebilir.
- **İnceleme sonrası eklenen dosya (B1b):** İnceleme açıkken terminalde bir dosya ekleyin, sonra
  onaylayın. Sonuç "İşlem kısmen tamamlandı" olur; eklenen dosya korunur.
- **Asla değişmemesi gerekenler:**
  - `~/Documents/accept/keep-me.txt`;
  - `~/Pictures/keep-photo.bin`;
  - Chromium'un `History` dosyası.
- **Parola penceresi:**

  | Ne yapıldı | Sonuç |
  |---|---|
  | İptal ya da yanlış parola | Hiçbir şey değişmez; Hosts sayfasındaki düzenlemeleriniz korunur ve "Değişiklik yapılmadı. Düzenlemeleriniz korundu…" yazar |
  | Korunan düzenlemelerle yeniden **Değişiklikleri incele**, doğru parola (`tuxmaidvm`) | Değişiklik yapılır; yedeği listelenir |

- **Beta.2 düzeltmeleri (E1–E8):** Kontrol listesinin E bölümü bu adayda düzeltilen her kusur
  için bir satır içerir:
  - Akıllı Temizlik'in son sonucu;
  - yeniden taramada seçim;
  - bildirimler;
  - Geçmiş'in kendiliğinden yenilenmesi ve Türkçe adlar;
  - kaydırma çubuğu;
  - açık temada İptal düğmesinin kenarı;
  - KDE'de büyütülmüş pencereyi küçültme (%100'de pencere panelin altına uzanır; bilinen
    sınırlama).

Her adımdan sonra sanal makinedeki bir terminalde şunu çalıştırın:

```sh
tuxmaid-accept-verify
```

Bu komut yalnızca okur. Her test dosyası için "unchanged", "in Trash (identical)" ya da "removed"
yazar. `MUST NOT CHANGE` yazan bir satır, hata demektir.

## 5. Geçti/kaldı nasıl kaydedilir?

- Kontrol listesindeki her satırın **Result** sütununa `PASS` ya da `FAIL` ve kısa bir not
  yazın.
- Yapamadığınız adımı boş bırakın; "geçti" olarak işaretlemeyin.
- En alttaki **Sign-off** tablosunu doldurun:
  - aday commit (`git rev-parse --short HEAD`);
  - masaüstü ve oturum (GNOME Wayland, KDE Wayland ...);
  - paket;
  - tarih;
  - karar.
- Doldurulan dosyayı commit'leyebilir ya da bana iletebilirsiniz. Sonuçları ben doldurmam ve
  sizin yerinize onaylamam.

## 6. Hata nasıl bildirilir?

GitHub'da **Bug report** şablonuyla bir issue açın. Şunları ekleyin:

- adım numarası (örneğin C3);
- beklenen ve gerçekleşen sonuç;
- masaüstü, oturum ve paket;
- `tuxmaid-accept-verify` çıktısı.

Ekran görüntüsü ve günlüklerde yalnızca sanal makinenin `tester` kullanıcısı görünür; kendi
kullanıcı adınızı, dosyalarınızı ya da parolanızı içeren bir görüntü eklemeyin.

Güvenlikle ilgili bir sorun (örneğin incelenmemiş bir dosyanın silinmesi) herkese açık issue ile
değil, GitHub'ın özel güvenlik bildirimi (**Security → Report a vulnerability**) ile bildirilir.
Ayrıntılar [SECURITY](../SECURITY.md) dosyasında.

## 7. Test ortamını güvenle silme

Sanal makineyi kapatın, sonra şunu çalıştırın:

```sh
scripts/acceptance-vm.sh dispose ubuntu-24.04      # ya da: dispose archlinux-kde
```

Bu komut yalnızca `build/vm/acceptance/` altındaki o sanal makinenin disk dosyasını siler.
Bilgisayarınıza hiçbir şey kurulmadığı için başka temizlik gerekmez.
