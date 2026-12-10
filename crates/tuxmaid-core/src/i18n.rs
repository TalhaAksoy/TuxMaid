use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    English,
    Turkish,
}

impl Language {
    pub fn code(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::Turkish => "tr",
        }
    }

    pub fn from_code(code: &str) -> Self {
        match code {
            "tr" => Self::Turkish,
            _ => Self::English,
        }
    }
}

/// Whether the Turkish catalogue has an entry for `key`, even one spelled like the English key
/// (product and tool names). Tests use it to prove that no rendered key lacks a translation.
pub fn has_turkish_entry(key: &str) -> bool {
    TRANSLATIONS_TR.contains_key(key)
}

/// Translate a stable English UI key into the selected language.
/// English is the canonical catalog; missing Turkish entries fail visibly in tests.
pub fn translate(key: &str, language: Language) -> &str {
    match language {
        Language::English => key,
        Language::Turkish => TRANSLATIONS_TR.get(key).copied().unwrap_or(key),
    }
}

/// Adds one Turkish entry. A key listed twice with two different translations is a mistake:
/// only the later one would ever be shown, so debug builds (and the tests) stop on it.
fn insert_once(
    table: &mut HashMap<&'static str, &'static str>,
    english: &'static str,
    turkish: &'static str,
) {
    if let Some(previous) = table.insert(english, turkish) {
        debug_assert_eq!(
            previous, turkish,
            "\"{english}\" has two Turkish translations"
        );
    }
}

static TRANSLATIONS_TR: std::sync::LazyLock<HashMap<&'static str, &'static str>> =
    std::sync::LazyLock::new(|| {
        let mut m = HashMap::new();

        // Navigation and common actions
        for (en, tr) in [
            ("TuxMaid", "TuxMaid"),
            ("Smart Clean", "Akıllı Temizlik"),
            ("Project Purge", "Proje Temizliği"),
            ("Developer Storage", "Geliştirici Alanı"),
            ("Memory & CPU", "Bellek ve CPU"),
            ("Storage Treemap", "Depolama Haritası"),
            ("Large & Old Files", "Büyük/Eski Dosyalar"),
            ("Smart Downloads", "Akıllı İndirmeler"),
            ("Browser Privacy", "Tarayıcı Gizliliği"),
            ("History & Recovery", "İşlem Geçmişi"),
            ("Settings", "Ayarlar"),
            ("Cleanup", "Temizlik"),
            ("Tools", "Araçlar"),
            ("System", "Sistem"),
            ("Ready", "Hazır"),
            ("Scan", "Tara"),
            ("Scan Now", "Şimdi Tara"),
            ("Scanning...", "Taranıyor..."),
            ("Scanning storage...", "Depolama taranıyor..."),
            ("Scanning User Caches", "Kullanıcı önbellekleri taranıyor"),
            ("Scanning Saved Application State", "Kaydedilmiş uygulama durumu taranıyor"),
            ("Scanning Browser Caches", "Tarayıcı önbellekleri taranıyor"),
            ("Scanning Installer Files", "Yükleyici dosyaları taranıyor"),
            ("Scanning Developer Tools", "Geliştirici araçları taranıyor"),
            ("Scanning Trash", "Çöp Kutusu taranıyor"),
            ("Scanning Temporary Files", "Geçici dosyalar taranıyor"),
            ("Scan Complete", "Tarama tamamlandı"),
            ("Browsers", "Tarayıcılar"),
            ("Downloads and Desktop", "İndirilenler ve Masaüstü"),
            ("Finding project folders", "Proje klasörleri bulunuyor"),
            ("Measuring project artifacts", "Proje çıktıları ölçülüyor"),
            ("folders", "klasör"),
            ("entries", "girdi"),
            ("Refresh", "Yenile"),
            ("Cancel", "İptal"),
            ("Close", "Kapat"),
            ("Dismiss", "Kapat"),
            ("Apply", "Uygula"),
            ("Authorize & Execute", "Yetkilendir ve Çalıştır"),
            ("Select All", "Tümünü Seç"),
            ("Deselect All", "Seçimi Kaldır"),
            ("Move to Trash", "Çöp Kutusuna Taşı"),
            ("Clean", "Temizle"),
            ("Remove", "Kaldır"),
            ("Restore", "Geri Yükle"),
            ("Stop", "Durdur"),
            ("Force Stop", "Zorla Durdur"),
            ("Age threshold", "Yaş sınırı"),
            ("days", "gün"),
            ("All Subtabs Selected", "Tüm Sekmelerde Seçilenler"),
            ("Move Selected to Trash", "Seçilenleri Çöp Kutusuna Taşı"),
            ("Local Processing", "Yerel İşleme"),
            ("No changes were made.", "Hiçbir değişiklik yapılmadı."),
            ("Operation completed.", "İşlem tamamlandı."),
            ("Operation completed with warnings.", "İşlem uyarılarla tamamlandı."),
            ("Failed", "Başarısız"),
            ("Skipped", "Atlandı"),
            ("Protected", "Korumalı"),
            ("Search", "Ara"),
            ("Min Size", "En Az Boyut"),
            ("Age", "Yaş"),
            ("Any Time", "Her Zaman"),
            ("days", "gün"),
            ("files", "dosya"),
            ("items", "öğe"),
            ("processes", "süreç"),
            ("reclaimed", "geri kazanıldı"),
            ("moved to Trash", "Çöp Kutusuna taşındı"),
            ("selected", "seçildi"),
            ("Total", "Toplam"),
            ("Path", "Yol"),
            ("Size", "Boyut"),
            ("Status", "Durum"),
            ("Action", "İşlem"),
            ("Name", "Ad"),
            ("Version", "Sürüm"),
            ("Warning", "Uyarı"),
            ("Notice", "Bildirim"),
            ("OK", "Tamam"),
            ("Back", "Geri"),
            ("Profile", "Profil"),
            ("Safe", "Güvenli"),
            ("Deep", "Derin"),
            ("Developer", "Geliştirici"),
            ("Aggressive", "Agresif"),
            ("Include Trash", "Çöp Kutusunu Dahil Et"),
            ("System Temp", "Sistem Geçici Dosyaları"),
            ("No items were selected.", "Hiçbir öğe seçilmedi."),
            ("Scan failed.", "Tarama başarısız oldu."),
            ("Loading...", "Yükleniyor..."),
            ("Cancelled.", "İptal edildi."),
            ("Search...", "Ara..."),
            ("Group by App", "Uygulamaya Göre Grupla"),
            ("All", "Tümü"),
            ("High Memory", "Yüksek Bellek"),
            ("Applications", "Uygulamalar"),
            ("Developer Tools", "Geliştirici Araçları"),
            ("System Processes", "Sistem Süreçleri"),
            ("Flutter / Dart", "Flutter / Dart"),
            ("Resident Memory (RSS)", "Yerleşik Bellek (RSS)"),
            ("CPU", "CPU"),
            ("Growth", "Artış"),
            ("Application", "Uygulama"),
            ("PID", "PID"),
            ("Terminate", "Sonlandır"),
            ("Send SIGTERM", "SIGTERM Gönder"),
            ("Send SIGKILL", "SIGKILL Gönder"),
            ("Visualize disk space with a responsive, squarified treemap.", "Disk alanını duyarlı ve orantılı bir ağaç haritasıyla görselleştirin."),
            ("Double-click a folder to open it.", "Bir klasörü açmak için çift tıklayın."),
            ("Hover over an item to inspect it.", "İncelemek için bir öğenin üzerine gelin."),
            ("No storage data yet.", "Henüz depolama verisi yok."),
            ("Partial total", "Kısmi toplam"),
            ("Subtotal", "Ara toplam"),
            ("Measuring…", "Ölçülüyor…"),
            ("Folder sizes include their subfolders. Each listing counts shared hard links once, so tiles are shares of this folder and are not a guarantee of reclaimable space.", "Klasör boyutları alt klasörlerini içerir. Her liste paylaşılan sabit bağlantıları bir kez sayar; bu nedenle kutular bu klasördeki paylardır ve geri kazanılabilir alan garantisi değildir."),
            ("Partial", "Kısmi"),
            ("Not measured", "Ölçülemedi"),
            ("Also in this folder", "Bu klasördeki diğer öğeler"),
            ("Entries without a drawn rectangle are listed here.", "Çizilmeyen öğeler burada listelenir."),
            ("No file sizes to draw yet. Open a folder from the list below.", "Henüz çizilecek dosya boyutu yok. Aşağıdaki listeden bir klasör açın."),
            ("Scan Home", "Ana Dizini Tara"),
            ("Scan Current", "Mevcut Dizini Tara"),
            ("Scanning home directory...", "Ana dizin taranıyor..."),
            ("Target", "Hedef"),
            ("System Health", "Sistem Sağlığı"),
            ("Git", "Git"),
            ("Architecture", "Mimari"),
            ("Available Disk Space", "Kullanılabilir Disk Alanı"),
            ("Installed", "Yüklü"),
            ("General", "Genel"),
            ("Appearance", "Görünüm"),
            ("Dark", "Koyu"),
            ("Light", "Açık"),
            ("Safety Whitelist", "Güvenli Liste"),
            ("Protected paths are excluded from every cleanup scan.", "Korumalı yollar tüm temizlik taramalarından hariç tutulur."),
            ("Add Rule", "Kural Ekle"),
            ("No custom whitelist rules configured.", "Özel güvenli liste kuralı yapılandırılmamış."),
            ("Whitelist rule", "Güvenli liste kuralı"),
            ("Protection", "Koruma"),
            ("Application Removal", "Uygulama Kaldırma"),
            ("Refresh Applications", "Uygulamaları Yenile"),
            ("Scanning installed applications...", "Yüklü uygulamalar taranıyor..."),
            ("No applications found.", "Uygulama bulunamadı."),
            ("Components & Leftovers", "Bileşenler ve Artıklar"),
            ("No related components were found.", "İlgili bileşen bulunamadı."),
            ("Package", "Paket"),
            ("Unverified", "Doğrulanamadı"),
            ("User-installed", "Kullanıcı kurulumu"),
            (
                "TuxMaid could not verify how this application was installed, so removal is unavailable.",
                "TuxMaid bu uygulamanın nasıl kurulduğunu doğrulayamadığı için kaldırma kullanılamıyor.",
            ),
            ("Watching", "İzleniyor"),
            ("min left", "dk kaldı"),
            ("min", "dk"),
            ("Collecting", "Toplanıyor"),
            ("Stable", "Sabit"),
            ("Growing", "Büyüyor"),
            ("10-minute growth", "10 dakikalık büyüme"),
            ("Parent application", "Üst uygulama"),
            ("None", "Yok"),
            (
                "Select a process to see its parent application and ten-minute history.",
                "Üst uygulamayı ve on dakikalık geçmişi görmek için bir süreç seçin.",
            ),
            ("Measurement window", "Ölçüm penceresi"),
            ("Executable", "Yürütülebilir dosya"),
            ("High memory", "Yüksek bellek"),
            ("Other", "Diğer"),
            ("RSS", "RSS"),
            ("process", "süreç"),
            (
                "10-minute window complete",
                "10 dakikalık pencere tamamlandı",
            ),
            ("User data", "Kullanıcı verisi"),
            ("Safe cache", "Güvenli önbellek"),
            ("Project Build Artifacts", "Proje Derleme Çıktıları"),
            ("Scan Projects", "Projeleri Tara"),
            ("Scanning project build artifacts...", "Proje derleme çıktıları taranıyor..."),
            ("No project build artifacts found.", "Proje derleme çıktısı bulunamadı."),
            ("Purge to Trash", "Çöpe Taşı"),
            ("Only generated artifacts with a valid project marker are shown.", "Yalnızca geçerli bir proje işaretçisine sahip üretilmiş çıktılar gösterilir."),
            ("Developer Caches", "Geliştirici Önbellekleri"),
            ("Scan Developer Storage", "Geliştirici Alanını Tara"),
            ("Scanning developer caches...", "Geliştirici önbellekleri taranıyor..."),
            ("No developer caches found.", "Geliştirici önbelleği bulunamadı."),
            ("Managed cache", "Yönetilen önbellek"),
            ("Large & Old Files", "Büyük/Eski Dosyalar"),
            ("Scan Large Files", "Büyük Dosyaları Tara"),
            ("Scanning large files...", "Büyük dosyalar taranıyor..."),
            ("No large files found.", "Büyük dosya bulunamadı."),
            ("Selected files are moved to Trash and remain recoverable.", "Seçilen dosyalar Çöp Kutusuna taşınır ve geri yüklenebilir."),
            ("Find Duplicates", "Kopyaları Bul"),
            ("Scanning duplicate files...", "Kopya dosyalar taranıyor..."),
            ("Reading duplicate candidates...", "Kopya adayları okunuyor..."),
            ("Hashing duplicate candidates...", "Kopya adaylarının özeti hesaplanıyor..."),
            ("No duplicates found.", "Kopya dosya bulunamadı."),
            ("Select Duplicates (Auto)", "Kopyaları Seç (Otomatik)"),
            ("At least one copy in every group is preserved.", "Her grupta en az bir kopya korunur."),
            ("Original", "Orijinal"),
            ("Copy", "Kopya"),
            ("Kept copy", "Korunacak kopya"),
            ("Duplicate waste", "Kopya israfı"),
            ("Smart Downloads", "Akıllı İndirmeler"),
            ("Scan Downloads", "İndirilenleri Tara"),
            ("Scanning Downloads...", "İndirilenler taranıyor..."),
            ("No files in this category.", "Bu kategoride dosya yok."),
            ("Select Safe Cleanable", "Güvenli Temizlenebilirleri Seç"),
            ("Installers", "Yükleyiciler"),
            ("Archives", "Arşivler"),
            ("Incomplete", "Tamamlanmamış"),
            ("Duplicates", "Kopyalar"),
            ("Archives (.zip, .tar)", "Arşivler (.zip, .tar)"),
            ("Incomplete (.crdownload)", "Tamamlanmamış (.crdownload)"),
            ("Duplicates (file (1).ext)", "Kopyalar (dosya (1).uzantı)"),
            ("Browser Storage", "Tarayıcı Depolaması"),
            ("Inspect Browsers", "Tarayıcıları İncele"),
            ("Clean Browser Caches", "Tarayıcı Önbelleklerini Temizle"),
            ("Scanning browser storage...", "Tarayıcı depolaması taranıyor..."),
            ("Disposable cache", "Geçici önbellek"),
            ("Protected site data", "Korumalı site verisi"),
            ("Cookies, sessions, history and site data are never selected.", "Çerezler, oturumlar, geçmiş ve site verileri hiçbir zaman seçilmez."),
            ("History", "Geçmiş"),
            ("Operation History", "İşlem Geçmişi"),
            ("Restorable Trash only", "Yalnızca geri yüklenebilir çöp öğeleri"),
            ("No restorable items found.", "Geri yüklenebilir öğe bulunamadı."),
            ("No recorded history.", "Kayıtlı geçmiş yok."),
            ("Date", "Tarih"),
            ("Original Location", "Orijinal Konum"),
            ("No longer in Trash", "Artık Çöp Kutusunda değil"),
            ("Review", "İnceleme"),
            ("Safety Review", "Güvenlik İncelemesi"),
            ("Review the exact targets before authorizing.", "Yetkilendirmeden önce hedefleri inceleyin."),
            ("Estimated size is not a guarantee of reclaimed space.", "Tahmini boyut, geri kazanılacak alanın garantisi değildir."),
            ("I explicitly authorize deletion of the selected user data and preferences.", "Seçilen kullanıcı verilerinin ve tercihlerinin silinmesini açıkça yetkilendiriyorum."),
            ("A review token is required.", "İnceleme jetonu gerekli."),
            ("Review expired or changed. Scan again.", "İnceleme süresi doldu veya değişti. Yeniden tarayın."),
            ("Completed", "Tamamlandı"),
            ("Could not save settings.", "Ayarlar kaydedilemedi."),
            ("Inspect process memory, sustained growth and terminate only what you reviewed.", "Süreç belleğini ve kalıcı artışı inceleyin; yalnızca gözden geçirdiğiniz süreçleri sonlandırın."),
            ("Installers, archives, incomplete files and duplicates are reviewed before removal.", "Yükleyiciler, arşivler, tamamlanmamış dosyalar ve kopyalar kaldırılmadan önce incelenir."),
            ("Language", "Dil"),
            ("No items found.", "Öğe bulunamadı."),
            ("No items scanned yet.", "Henüz öğe taranmadı."),
            ("No processes found.", "Süreç bulunamadı."),
            ("Operation failed.", "İşlem başarısız oldu."),
            ("Reclaim rebuildable caches without deleting runtimes, tools or project sources.", "Çalışma ortamlarını, araçları veya proje kaynaklarını silmeden yeniden oluşturulabilir önbellekleri geri kazanın."),
            ("Remove an application together with the exact related files it owns.", "Bir uygulamayı sahip olduğu tam ilgili dosyalarla birlikte kaldırın."),
            ("Restored", "Geri yüklendi"),
            ("Review caches, logs and rebuildable files before removing anything.", "Herhangi bir şeyi kaldırmadan önce önbellekleri, günlükleri ve yeniden oluşturulabilir dosyaları inceleyin."),
            ("Review every operation and restore items that are still in Trash.", "Her işlemi inceleyin ve hâlâ Çöp Kutusunda olan öğeleri geri yükleyin."),
            ("Moderate", "Orta"),
            ("System Architecture", "Sistem Mimarisi"),
            ("Git Version Control", "Git Sürüm Kontrolü"),
            ("Granted", "İzin verildi"),
            ("Not granted", "İzin verilmedi"),
            ("Not installed", "Yüklü değil"),
            ("Missing", "Eksik"),
            ("Permanent delete", "Kalıcı silme"),
            ("Permanent delete contents", "İçeriği kalıcı olarak sil"),
            ("Manager command", "Yönetici komutu"),
            ("Manual cache fallback", "Manuel önbellek alternatifi"),
            ("Clean directory contents", "Dizin içeriğini temizle"),
            ("Owning manager command", "Sahip yönetici komutu"),
            ("User caches", "Kullanıcı önbellekleri"),
            ("Browser caches", "Tarayıcı önbellekleri"),
            ("Application caches", "Uygulama önbellekleri"),
            ("Developer tools", "Geliştirici araçları"),
            ("Package-manager caches", "Paket yöneticisi önbellekleri"),
            ("Temporary files", "Geçici dosyalar"),
            ("Trash", "Çöp Kutusu"),
            ("Installer files", "Yükleyici dosyaları"),
            ("Information only", "Yalnızca bilgi"),
            ("Cache", "Önbellek"),
            ("Logs", "Günlükler"),
            ("Saved State", "Kaydedilmiş Durum"),
            ("Preferences", "Tercihler"),
            ("Application Support", "Uygulama Desteği"),
            ("Container", "Konteyner"),
            ("HTTP Storage", "HTTP Depolaması"),
            ("Operation", "İşlem"),
            ("Error", "Hata"),
            ("Free", "Boş"),
            ("Used", "Kullanılan"),
            ("Total", "Toplam"),
            ("Safety Review", "Güvenlik İncelemesi"),
            ("Reversible via Trash", "Çöp Kutusundan Geri Alınabilir"),
            ("Permanent Action", "Kalıcı İşlem"),
            ("Process Signal", "İşlem Sinyali"),
            (
                "Re-read every target before authorizing. Single-use token validates exact targets at execution.",
                "Onaylamadan önce tüm hedefleri kontrol edin. Tek kullanımlık jeton çalıştırma anında hedefleri yeniden doğrular.",
            ),
            ("Token active", "Onay geçerli"),
            (
                "Token expired — stage again",
                "Jetonun süresi doldu — yeniden hazırlayın",
            ),
            ("App closure required", "Uygulamanın kapatılması gerekir"),
            ("Extra opt-in needed", "Ek onay gerekli"),
            ("Authorization Summary", "Onay Özeti"),
            ("Targets", "Hedefler"),
            ("Estimated Reclaim", "Tahmini Kazanım"),
            ("Recovery Mode", "Kurtarma Modu"),
            (
                "Enter does not authorize. Click “{button}” or focus it and press Space.",
                "Enter tuşu onay vermez. “{button}” düğmesine tıklayın ya da ona odaklanıp Boşluk tuşuna basın.",
            ),
            (
                "Review the proposed change before authorizing it.",
                "Yetkilendirmeden önce önerilen değişikliği inceleyin.",
            ),
            ("Backup kept", "Yedek tutulur"),
            ("Smart Scan", "Akıllı Tarama"),
            ("Scanning", "Taranıyor"),
            ("Ready to Scan", "Taramaya Hazır"),
            ("Found Recoverable Space", "Geri Kazanılabilir Alan Bulundu"),
            ("Select Safe Cleanup", "Güvenli Temizliği Seç"),
            ("Select All Items", "Tüm Öğeleri Seç"),
            ("Reclaimable", "Geri Kazanılabilir"),
            (
                "Only verified disposable caches",
                "Yalnızca doğrulanmış tek kullanımlık önbellekler",
            ),
            (
                "Adds removable app & build caches",
                "Kaldırılabilir uygulama ve derleme önbelleklerini ekler",
            ),
            ("Trash-First Recovery", "Önce Çöp Kutusu"),
            (
                "Symlink & Ownership Verified",
                "Sembolik Bağ ve Sahiplik Doğrulandı",
            ),
            ("System Integrity Preserved", "Sistem Bütünlüğü Korundu"),
            ("All categories", "Tüm kategoriler"),
            ("Items", "Öğeler"),
            ("Expand", "Genişlet"),
            ("Collapse", "Daralt"),
            ("Low risk", "Düşük risk"),
            ("Moderate risk", "Orta risk"),
            ("High risk", "Yüksek risk"),
            ("Scan Browsers", "Tarayıcıları Tara"),
            ("Cookies Preserved", "Çerezler Korundu"),
            (
                "Passwords & Bookmarks Untouched",
                "Parolalar ve Yer İmleri Dokunulmadı",
            ),
            ("Caches Only", "Yalnızca Önbellekler"),
            ("Disposable caches", "Tek kullanımlık önbellekler"),
            (
                "Protected personal data (excluded)",
                "Korumalı kişisel veriler (hariç tutuldu)",
            ),
            ("Browser running", "Tarayıcı çalışıyor"),
            ("Browser closed", "Tarayıcı kapalı"),
            (
                "Close browser before cleaning",
                "Temizlemeden önce tarayıcıyı kapatın",
            ),
            ("Recent Operations", "Son İşlemler"),
            ("Volume Space", "Birim Alanı"),
            ("Memory Load", "Bellek Yükü"),
            ("System Health", "Sistem Sağlığı"),
            (
                "Toolchain & Build Caches",
                "Araç Zinciri ve Derleme Önbellekleri",
            ),
            ("Review Carefully", "Dikkatle İncele"),
            (
                "Always Verify Before Deleting",
                "Silmeden Önce Her Zaman Doğrulayın",
            ),
            (
                "Dependency & Build Artifacts",
                "Bağımlılık ve Derleme Çıktıları",
            ),
            ("Source Code Untouched", "Kaynak Kodu Dokunulmaz"),
            ("Marker Verified", "İşaretçi Doğrulandı"),
            ("Selected artifacts", "Seçili çıktılar"),
            (
                "PID Reuse Guard Active",
                "PID Yeniden Kullanım Koruması Etkin",
            ),
            ("Graceful SIGTERM Only", "Yalnızca Nazik SIGTERM"),
            ("Process details", "İşlem ayrıntıları"),
            (
                "Loading application components…",
                "Uygulama bileşenleri yükleniyor…",
            ),
            ("Installed apps", "Yüklü uygulamalar"),
            ("Ownership status", "Sahiplik durumu"),
            ("Manager-backed", "Paket yöneticisi doğrulandı"),
            ("Manual removal", "Manuel kaldırma"),
            ("Size-First SHA-256 Hashing", "Önce Boyut, Sonra SHA-256 Özeti"),
            (
                "Always Keeps At Least One Copy",
                "Her Zaman En Az Bir Kopyayı Korur",
            ),
            (
                "Trash Recovery Available",
                "Çöp Kutusundan Kurtarma Etkin",
            ),
            ("Copies", "Kopya"),
            ("Reclaimable Savings", "Geri Kazanılabilir Tasarruf"),
            ("Whitelist Enforced", "Beyaz Liste Uygulanır"),
            ("Folders", "Klasörler"),
            ("Files", "Dosyalar"),
            ("Clusters", "Kümeler"),
            ("Inspect & Trash", "İncele ve Çöp Kutusuna Taşı"),
            ("Restore to Original Path", "Özgün Yola Geri Yükle"),
            ("Recent Operations", "Son İşlemler"),
            ("Appearance & Language", "Görünüm ve Dil"),
            ("Scan Defaults", "Tarama Varsayılanları"),
            ("Protected Whitelist", "Korumalı Beyaz Liste"),
            ("Updates & Transparency", "Güncellemeler ve Şeffaflık"),
        ] {
            insert_once(&mut m, en, tr);
        }
        // Safety review: plan impacts, opt-ins, item reasons and operation results
        for (en, tr) in [
            ("more in History", "tanesi İşlem Geçmişi'nde"),
            ("Operation finished with problems.", "İşlem sorunlarla tamamlandı."),
            ("Nothing was changed.", "Hiçbir şey değiştirilmedi."),
            (
                "Wait for the scan to finish before reviewing.",
                "İncelemeden önce taramanın bitmesini bekleyin.",
            ),
            (
                "Verified copies (same name and content)",
                "Doğrulanmış kopyalar (aynı ad ve içerik)",
            ),
            ("Mixed", "Karışık"),
            ("permanent", "kalıcı"),
            ("Restore from Trash", "Çöp Kutusundan Geri Yükle"),
            (
                "I authorize moving my selected personal files to the Trash.",
                "Seçtiğim kişisel dosyaların Çöp Kutusuna taşınmasına izin veriyorum.",
            ),
            (
                "I understand the selected items are deleted permanently and cannot be restored.",
                "Seçilen öğelerin kalıcı olarak silineceğini ve geri getirilemeyeceğini anlıyorum.",
            ),
            (
                "I understand SIGKILL stops the process immediately and its unsaved work is lost.",
                "SIGKILL'in işlemi hemen durduracağını ve kaydedilmemiş çalışmanın kaybolacağını anlıyorum.",
            ),
            (
                "Only the exact reviewed cleanup actions below will be requested.",
                "Yalnızca aşağıda incelenen temizlik işlemleri istenecek.",
            ),
            (
                "The listed Trash items are deleted permanently. Items moved to Trash later are not touched.",
                "Listelenen Çöp Kutusu öğeleri kalıcı olarak silinir. Çöp Kutusuna daha sonra taşınan öğelere dokunulmaz.",
            ),
            (
                "The app must be closed. User-data components require explicit opt-in.",
                "Uygulama kapalı olmalı. Kullanıcı verisi bileşenleri açık onay gerektirir.",
            ),
            (
                "Project source is never touched; only proven generated artifacts move to Trash.",
                "Proje kaynağına asla dokunulmaz; yalnızca üretildiği kanıtlanan çıktılar Çöp Kutusuna taşınır.",
            ),
            (
                "Manager-safe cache deletion; tool binaries and runtimes will not be deleted.",
                "Yöneticiye uygun önbellek silme; araç ikili dosyaları ve çalışma ortamları silinmez.",
            ),
            (
                "SIGKILL immediately halts process execution. Unsaved work may be lost.",
                "SIGKILL işlemi hemen durdurur. Kaydedilmemiş çalışma kaybolabilir.",
            ),
            (
                "SIGTERM requests graceful process shutdown. Applications may lose unsaved work.",
                "SIGTERM işlemden düzgünce kapanmasını ister. Uygulamalar kaydedilmemiş çalışmayı kaybedebilir.",
            ),
            (
                "Selected files will move to ~/.Trash. Trash remains recoverable until emptied.",
                "Seçilen dosyalar ~/.Trash klasörüne taşınır. Çöp Kutusu boşaltılana kadar geri alınabilir.",
            ),
            (
                "Selected downloads will move to ~/.Trash.",
                "Seçilen indirmeler ~/.Trash klasörüne taşınır.",
            ),
            (
                "The item moves back to its original location. An existing file there is never replaced.",
                "Öğe özgün konumuna geri taşınır. Orada var olan bir dosyanın üzerine asla yazılmaz.",
            ),
            (
                "Only disposable browser caches are removed. Cookies, sessions and site data stay untouched.",
                "Yalnızca atılabilir tarayıcı önbellekleri silinir. Çerezler, oturumlar ve site verileri olduğu gibi kalır.",
            ),
            ("User application cache", "Kullanıcı uygulama önbelleği"),
            ("Application and system log file", "Uygulama ve sistem günlük dosyası"),
            (
                "Window state and saved application data",
                "Pencere durumu ve kaydedilmiş uygulama verisi",
            ),
            (
                "Disposable browser cache; cookies, sessions and site data are excluded",
                "Atılabilir tarayıcı önbelleği; çerezler, oturumlar ve site verileri hariç",
            ),
            (
                "Disposable browser cache; site data is excluded",
                "Atılabilir tarayıcı önbelleği; site verileri hariç",
            ),
            (
                "Older installer image (reversible Trash move)",
                "Eski yükleyici kalıbı (geri alınabilir Çöp Kutusu taşıması)",
            ),
            (
                "Permanently deletes the items in Trash; each item is listed for review",
                "Çöp Kutusundaki öğeleri kalıcı olarak siler; her öğe inceleme için listelenir",
            ),
            ("Item in Trash; deleted permanently", "Çöp Kutusundaki öğe; kalıcı olarak silinir"),
            ("System temporary directory item", "Sistem geçici klasörü öğesi"),
            ("User-selected disk analyzer item", "Disk haritasında seçilen öğe"),
            (
                "Redundant duplicate copy; a byte-identical copy is verified to remain",
                "Fazla kopya; bayt bayt aynı bir kopyanın kaldığı doğrulanır",
            ),
            (
                "User-selected large/old file candidate",
                "Seçilen büyük/eski dosya adayı",
            ),
            (
                "Categorized download item (installer, archive, stale partial download or verified copy)",
                "Sınıflandırılmış indirme (yükleyici, arşiv, eski yarım indirme veya doğrulanmış kopya)",
            ),
            (
                "Build artifacts, intermediate files, and module indexes",
                "Derleme çıktıları, ara dosyalar ve modül dizinleri",
            ),
            (
                "Symbols for previously connected iOS devices; needed to symbolicate their crash logs and re-copied when a device reconnects",
                "Daha önce bağlanan iOS aygıtlarının sembolleri; çökme günlüklerini çözmek için gerekir ve aygıt yeniden bağlanınca tekrar kopyalanır",
            ),
            ("iOS Simulator assets and runtime caches", "iOS Simulator varlıkları ve çalışma önbellekleri"),
            ("Global tarball download cache for npm", "npm için genel tarball indirme önbelleği"),
            ("Bun package install cache", "Bun paket kurulum önbelleği"),
            ("Python wheel and source download cache", "Python wheel ve kaynak indirme önbelleği"),
            ("Analysis", "Analiz"),
            ("Local system utility", "Yerel sistem aracı"),
            ("used", "kullanılan"),
            ("Scan again", "Yeniden tara"),
            (
                "Find reclaimable space. Review every change.",
                "Geri kazanılabilir alanı bulun. Her değişikliği inceleyin.",
            ),
            ("Reclaimable storage", "Geri kazanılabilir alan"),
            ("categories", "kategori"),
            ("category", "kategori"),
            ("Ready for review", "İncelemeye hazır"),
            ("Nothing deleted", "Hiçbir şey silinmedi"),
            ("Last cleanup", "Son temizlik"),
            (
                "Moves {value} back to its original location",
                "{value} öğesini özgün konumuna geri taşır",
            ),
            ("Terminate process {value}", "{value} sürecini sonlandır"),
            (
                "Clean the {value} download cache",
                "{value} indirme önbelleğini temizle",
            ),
            ("Move Selection to Trash", "Seçimi Çöp Kutusuna Taşı"),
            ("Clean Duplicate Files", "Yinelenen Dosyaları Temizle"),
            (
                "Move Large & Old Files to Trash",
                "Büyük ve Eski Dosyaları Çöp Kutusuna Taşı",
            ),
            ("Clean Categorized Downloads", "Sınıflandırılmış İndirmeleri Temizle"),
            ("Move to Trash (recoverable)", "Çöp Kutusuna taşı (geri alınabilir)"),
            ("Create a snapshot of {value}", "{value} için anlık görüntü oluştur"),
            ("Delete snapshot {value}", "{value} numaralı anlık görüntüyü sil"),
            ("Enable repository {value}", "{value} deposunu etkinleştir"),
            ("Disable repository {value}", "{value} deposunu devre dışı bırak"),
            ("Clean {value}", "{value} temizliği"),
            ("Project Artifact Purge", "Proje Çıktılarını Temizleme"),
            ("Process", "Süreç"),
            ("Refused", "Reddedildi"),
            ("Can be undone on this page", "Bu sayfadan geri alınabilir"),
            (
                "{count} earlier warnings were removed to make room; History lists every operation.",
                "Yer açmak için daha önceki {count} uyarı kaldırıldı; Geçmiş her işlemi listeler.",
            ),
            (
                "{count} files changed while they were compared and were left out.",
                "{count} dosya karşılaştırılırken değişti ve sonuca alınmadı.",
            ),
            (
                "{count} files could not be read and were left out.",
                "{count} dosya okunamadı ve sonuca alınmadı.",
            ),
            ("Cancelled", "İptal edildi"),
            ("Not authorized", "Yetki verilmedi"),
            ("Restored from Trash", "Çöp Kutusundan geri yüklendi"),
            ("Browser Cache Cleanup", "Tarayıcı Önbelleği Temizliği"),
            (
                "The change was not made. Your edits are kept: review them again to retry.",
                "Değişiklik yapılmadı. Düzenlemeleriniz korundu: yeniden denemek için tekrar inceleyin.",
            ),
            ("Cleanup not completed", "Temizlik tamamlanmadı"),
            (
                "Review cancelled. Nothing was deleted.",
                "İnceleme iptal edildi. Hiçbir şey silinmedi.",
            ),
            ("Scan completed", "Tarama tamamlandı"),
            ("Scan results", "Tarama sonuçları"),
            ("Select all", "Tümünü seç"),
            ("Clear all", "Seçimi Kaldır"),
            ("review required", "inceleme gerekli"),
            ("Review selected", "Seçilenleri incele"),
            (
                "Personal files, cookies and sessions stay untouched.",
                "Kişisel dosyalar, çerezler ve oturumlar korunur.",
            ),
            ("Verified target", "Doğrulanmış hedef"),
            (
                "Disposable application and system caches",
                "Atılabilir uygulama ve sistem önbellekleri",
            ),
            (
                "Disposable cache only · site data protected",
                "Yalnızca atılabilir önbellek · site verisi korunur",
            ),
            (
                "Rebuildable application caches",
                "Yeniden oluşturulabilir uygulama önbellekleri",
            ),
            (
                "Rebuildable developer data",
                "Yeniden oluşturulabilir geliştirici verisi",
            ),
            (
                "Downloaded packages and cached archives",
                "İndirilmiş paketler ve önbelleğe alınmış arşivler",
            ),
            (
                "Temporary files recreated on demand",
                "İhtiyaç anında yeniden oluşturulan geçici dosyalar",
            ),
            ("Permanent · reviewed separately", "Kalıcı · ayrıca incelenir"),
            (
                "Unused installation packages",
                "Kullanılmayan kurulum paketleri",
            ),
            ("Old installers", "Eski yükleyiciler"),
            ("Developer caches", "Geliştirici önbellekleri"),
            (
                "Review the proposed cleanup before authorizing changes.",
                "Değişiklikleri yetkilendirmeden önce önerilen temizliği inceleyin.",
            ),
            (
                "Open a folder to inspect what occupies it.",
                "Neyin yer kapladığını görmek için bir klasör açın.",
            ),
            ("item", "öğe"),
        ] {
            insert_once(&mut m, en, tr);
        }

        // BEGIN catalogue block: linux-foundation
        for (en, tr) in [
            ("Duplicate Finder", "Kopya Dosyalar"),
            ("Logs & diagnostics", "Günlükler ve tanılama"),
            ("Old logs and diagnostic reports", "Eski günlükler ve tanılama raporları"),
            ("Show in Folder", "Klasörde Göster"),
            ("Home Storage", "Ev Dizini Alanı"),
            ("Scans and cleanup run locally on this computer.", "Taramalar ve temizlik bu bilgisayarda yerel olarak çalışır."),
            ("TuxMaid sends nothing over the network. Available updates are read from metadata your package manager already downloaded; TuxMaid never refreshes it.", "TuxMaid ağ üzerinden hiçbir şey göndermez. Mevcut güncellemeler paket yöneticinizin zaten indirdiği üst veriden okunur; TuxMaid onu asla yenilemez."),
            ("This System", "Bu Sistem"),
            ("Distribution", "Dağıtım"),
            ("Kernel", "Çekirdek"),
            ("Desktop", "Masaüstü"),
            ("Session", "Oturum"),
            ("Unknown", "Bilinmiyor"),
            ("not found", "bulunamadı"),
            ("TuxMaid runs in a sandbox: host package, service and disk management are unavailable.", "TuxMaid bir korumalı alanda çalışıyor: ana sistemin paket, servis ve disk yönetimi kullanılamaz."),
            ("Installers (.deb, .rpm, .pkg.tar.zst)", "Yükleyiciler (.deb, .rpm, .pkg.tar.zst)"),
            ("Includes Cargo, npm, pip, Go and Gradle caches", "Cargo, npm, pip, Go ve Gradle önbelleklerini kapsar"),
            ("Protected System Services Locked", "Korumalı Sistem Servisleri Kilitli"),
            ("Btrfs Snapshots", "Btrfs Anlık Görüntüleri"),
            ("Your home folder is searched recursively. Hidden folders, application data and version-control metadata are skipped, and generated artifact contents are not searched for nested projects. A folder TuxMaid is not allowed to read is omitted instead of guessed at. Root access is never used.", "Ev klasörünüz özyinelemeli olarak taranır. Gizli klasörler, uygulama verileri ve sürüm denetimi meta verileri atlanır; üretilmiş çıktıların içinde iç içe proje aranmaz. TuxMaid'in okumasına izin verilmeyen bir klasör tahmin edilmek yerine atlanır. Root erişimi asla kullanılmaz."),
            ("Estimated sizes are not guaranteed reclaimed space: hard links, reflinks, Btrfs shared extents and snapshots can keep data allocated.", "Tahmini boyutlar geri kazanılacak alanın garantisi değildir: sabit bağlantılar, reflink'ler, Btrfs paylaşılan blokları ve anlık görüntüler verinin diskte kalmasına yol açabilir."),
            ("Selected files will move to the Trash. They remain recoverable until the Trash is emptied.", "Seçilen dosyalar Çöp Kutusu'na taşınır. Çöp Kutusu boşaltılana kadar geri alınabilirler."),
            ("Selected copies move to the Trash. Before each move TuxMaid re-reads the file and a kept copy and stops if they are no longer identical.", "Seçilen kopyalar Çöp Kutusu'na taşınır. Her taşımadan önce TuxMaid dosyayı ve tutulan kopyayı yeniden okur; artık aynı değillerse durur."),
            ("Recoverable from the Trash. Reflinked or hard-linked copies may free less space than shown.", "Çöp Kutusu'ndan geri alınabilir. Reflink'li veya sabit bağlantılı kopyalar gösterilenden daha az alan açabilir."),
            ("Recoverable from the Trash.", "Çöp Kutusu'ndan geri alınabilir."),
            ("Selected downloads will move to the Trash.", "Seçilen indirmeler Çöp Kutusu'na taşınır."),
            ("Scanning Thumbnails", "Küçük resimler taranıyor"),
            ("Scanning Package Caches", "Paket önbellekleri taranıyor"),
            ("Scanning Crash Reports", "Çökme raporları taranıyor"),
            ("Thumbnail cache", "Küçük resim önbelleği"),
            ("Thumbnails", "Küçük resimler"),
            ("Crash reports", "Çökme raporları"),
            ("Image previews regenerated on demand", "İstendiğinde yeniden oluşturulan resim önizlemeleri"),
            ("Crash reports of your programs", "Programlarınızın çökme raporları"),
            ("Image previews that file managers regenerate on demand", "Dosya yöneticilerinin istendiğinde yeniden oluşturduğu resim önizlemeleri"),
            ("Cloned PKGBUILDs and built packages of an AUR helper; installed packages are not affected", "Bir AUR yardımcısının klonladığı PKGBUILD'ler ve derlediği paketler; kurulu paketler etkilenmez"),
            ("Crash report written by Apport for one of your programs", "Apport'un programlarınızdan biri için yazdığı çökme raporu"),
            ("Old temporary item that no running process uses", "Çalışan hiçbir sürecin kullanmadığı eski geçici öğe"),
            ("Older installer package or disk image (reversible Trash move)", "Eski yükleyici paketi veya disk görüntüsü (Çöp Kutusu'na geri alınabilir taşıma)"),
            ("Some cleanup locations could not be read. Review the listed issues.", "Bazı temizlik konumları okunamadı. Listelenen sorunları inceleyin."),
            ("Smart Clean does not run manager commands; use the Packages module", "Akıllı Temizlik yönetici komutu çalıştırmaz; Paketler bölümünü kullanın"),
            ("Rust / Cargo Registry Archives", "Rust / Cargo kayıt defteri arşivleri"),
            ("Rust / Cargo Git Repositories", "Rust / Cargo Git depoları"),
            ("npm Cache", "npm önbelleği"),
            ("Yarn Cache", "Yarn önbelleği"),
            ("Bun Cache", "Bun önbelleği"),
            ("pnpm Store", "pnpm deposu"),
            ("pip Cache", "pip önbelleği"),
            ("Poetry Cache", "Poetry önbelleği"),
            ("Poetry Artifacts", "Poetry çıktıları"),
            ("uv Cache", "uv önbelleği"),
            ("Go Build Cache", "Go derleme önbelleği"),
            ("Go Module Cache", "Go modül önbelleği"),
            ("Gradle Caches", "Gradle önbellekleri"),
            ("Maven Repository", "Maven deposu"),
            ("Dart / Flutter Pub Cache", "Dart / Flutter Pub önbelleği"),
            ("Android SDK", "Android SDK"),
            ("Android Virtual Devices (AVD)", "Android sanal cihazları (AVD)"),
            ("node-gyp Headers", "node-gyp başlıkları"),
            ("Electron Downloads", "Electron indirmeleri"),
            ("sccache", "sccache"),
            ("ccache", "ccache"),
            ("Podman Storage", "Podman deposu"),
            ("Downloaded .crate archive packages", "İndirilen .crate arşiv paketleri"),
            ("Cloned git dependencies for Cargo projects", "Cargo projeleri için klonlanan git bağımlılıkları"),
            ("Content-addressable tarball cache for npm", "npm için içerik adresli tarball önbelleği"),
            ("Yarn classic package cache", "Yarn classic paket önbelleği"),
            ("Bun package install cache", "Bun paket kurulum önbelleği"),
            ("Hard-linked content-addressable store; clean it with `pnpm store prune`", "Sabit bağlantılı içerik adresli depo; `pnpm store prune` ile temizleyin"),
            ("Python wheel and source download cache", "Python wheel ve kaynak indirme önbelleği"),
            ("Poetry package metadata cache; virtual environments are kept", "Poetry paket meta veri önbelleği; sanal ortamlar korunur"),
            ("Downloaded Poetry wheels and sdists; virtual environments are kept", "İndirilen Poetry wheel ve sdist dosyaları; sanal ortamlar korunur"),
            ("Environments may link into this cache; clean it with `uv cache clean`", "Ortamlar bu önbelleğe bağlantı verebilir; `uv cache clean` ile temizleyin"),
            ("Compiled Go package cache, rebuilt on demand", "Derlenmiş Go paket önbelleği, gerektiğinde yeniden oluşturulur"),
            ("Read-only module downloads; clean them with `go clean -modcache`", "Salt okunur modül indirmeleri; `go clean -modcache` ile temizleyin"),
            ("Downloaded dependencies and transform caches for Gradle", "Gradle için indirilen bağımlılıklar ve dönüşüm önbellekleri"),
            ("Local Maven artifacts; offline builds depend on it", "Yerel Maven çıktıları; çevrimdışı derlemeler bunlara bağlıdır"),
            ("Pub packages; clean them with `dart pub cache clean`", "Pub paketleri; `dart pub cache clean` ile temizleyin"),
            ("Installed Android SDK packages; manage them with sdkmanager", "Kurulu Android SDK paketleri; sdkmanager ile yönetin"),
            ("Configured Android emulator virtual device disks", "Yapılandırılmış Android emülatörü sanal cihaz diskleri"),
            ("Downloaded Node.js headers for native addon builds", "Yerel eklenti derlemeleri için indirilen Node.js başlıkları"),
            ("Cached Electron release archives", "Önbelleğe alınmış Electron sürüm arşivleri"),
            ("Shared compilation cache for Rust and C/C++", "Rust ve C/C++ için paylaşılan derleme önbelleği"),
            ("C/C++ compiler cache with its own configuration; clean it with `ccache -C`", "Kendi yapılandırması olan C/C++ derleyici önbelleği; `ccache -C` ile temizleyin"),
            ("Rootless container images and layers; manage them with `podman system prune`", "Rootless konteyner imajları ve katmanları; `podman system prune` ile yönetin"),
            ("Protected Data Excluded", "Korumalı Veriler Hariç"),
            ("Cargo, npm, pip, Go, Gradle and more", "Cargo, npm, pip, Go, Gradle ve diğerleri"),
            ("Process termination authorization is single-use and PID-bound.", "Süreç sonlandırma yetkisi tek kullanımlıktır ve PID'ye bağlıdır."),
        ] {
            insert_once(&mut m, en, tr);
        }
        // END catalogue block: linux-foundation

        // BEGIN catalogue block: phase3-monitoring
        for (en, tr) in [
            ("Active", "Etkin"),
            ("A live overview of this system. Values the hardware does not report are shown as unavailable.", "Bu sistemin canlı özeti. Donanımın bildirmediği değerler kullanılamıyor olarak gösterilir."),
            ("Asleep", "Uykuda"),
            ("A sleeping GPU is never queried, so monitoring does not wake it. Intel utilization needs the i915 PMU and is not shown.", "Uykudaki bir GPU hiç sorgulanmaz; böylece izleme onu uyandırmaz. Intel kullanım oranı i915 PMU gerektirir ve gösterilmez."),
            ("Asleep — not queried, so it stays asleep", "Uykuda — uyanmaması için sorgulanmıyor"),
            ("Available", "Kullanılabilir"),
            ("Average clock", "Ortalama saat hızı"),
            ("Battery", "Pil"),
            ("Battery holds less than 80% of its design capacity:", "Pil, tasarım kapasitesinin %80'inden azını tutuyor:"),
            ("Busy", "Meşgul"),
            ("Capacity", "Kapasite"),
            ("Changing", "Değişiyor"),
            ("Charge", "Şarj"),
            ("Charge cycles", "Şarj döngüsü"),
            ("Chip", "Yonga"),
            ("cores", "çekirdek"),
            ("Current clocks", "Güncel saat hızları"),
            ("Dashboard", "Pano"),
            ("Device", "Aygıt"),
            ("Disk I/O", "Disk G/Ç"),
            ("Disks", "Diskler"),
            ("Disk SMART health is in Hardware & Health.", "Disk SMART sağlığı Donanım ve Sağlık bölümündedir."),
            ("Download", "İndirme"),
            ("Driver", "Sürücü"),
            ("Filesystem nearly full:", "Dosya sistemi neredeyse dolu:"),
            ("Firmware", "Ürün yazılımı"),
            ("Form factor", "Kasa türü"),
            ("Frequency governor", "Frekans yöneticisi"),
            ("Graphics", "Grafik"),
            ("Hardware & Health", "Donanım ve Sağlık"),
            ("Health", "Sağlık"),
            ("Health (full / design)", "Sağlık (tam / tasarım)"),
            ("Health not reported by the firmware", "Sağlık ürün yazılımı tarafından bildirilmiyor"),
            ("Installed (usable)", "Kurulu (kullanılabilir)"),
            ("Interface", "Arayüz"),
            ("items found by Smart Clean in this session", "öğe bu oturumda Akıllı Temizlik tarafından bulundu"),
            ("Limit", "Sınır"),
            ("Live CPU, memory, network, disk and GPU activity. History is kept in memory only.", "Canlı CPU, bellek, ağ, disk ve GPU etkinliği. Geçmiş yalnızca bellekte tutulur."),
            ("Load", "Yük"),
            ("Manufacturer", "Üretici"),
            ("max", "en fazla"),
            ("Memory", "Bellek"),
            ("Memory modules", "Bellek modülleri"),
            ("Memory pressure (available / swap used):", "Bellek baskısı (kullanılabilir / kullanılan takas):"),
            ("Metrics unavailable", "Ölçümler kullanılamıyor"),
            ("Model", "Model"),
            ("Module details need administrator access (SMBIOS); not read", "Modül ayrıntıları yönetici erişimi (SMBIOS) gerektirir; okunmadı"),
            ("more in Hardware & Health", "tanesi Donanım ve Sağlık bölümünde"),
            ("Motherboard", "Anakart"),
            ("n/a", "yok"),
            ("Network", "Ağ"),
            ("No", "Hayır"),
            ("No GPU found through DRM", "DRM üzerinden GPU bulunamadı"),
            ("No hwmon sensors exposed", "hwmon algılayıcısı yok"),
            ("No physical disks found", "Fiziksel disk bulunamadı"),
            ("No swap configured", "Takas alanı yapılandırılmamış"),
            ("No system battery", "Sistem pili yok"),
            ("Not reported", "Bildirilmiyor"),
            ("Not scanned yet. Scanning only reads; nothing is deleted.", "Henüz taranmadı. Tarama yalnızca okur; hiçbir şey silinmez."),
            ("No warnings from the available sensors", "Mevcut algılayıcılardan uyarı yok"),
            ("On AC power", "Şebeke gücünde"),
            ("Open System Monitor", "Sistem İzleyiciyi Aç"),
            ("Pause", "Duraklat"),
            ("Paused", "Duraklatıldı"),
            ("PCI address", "PCI adresi"),
            ("Per core", "Çekirdek başına"),
            ("Power state", "Güç durumu"),
            ("Primary display GPU", "Birincil ekran GPU'su"),
            ("Processor", "İşlemci"),
            ("R", "O"),
            ("RAM used %", "Kullanılan RAM %"),
            ("Read", "Okuma"),
            ("Reading hardware information…", "Donanım bilgisi okunuyor…"),
            ("Reading system state…", "Sistem durumu okunuyor…"),
            ("Resume", "Sürdür"),
            ("Review in Smart Clean", "Akıllı Temizlik'te İncele"),
            ("Scan with Smart Clean", "Akıllı Temizlik ile Tara"),
            ("Sensor", "Algılayıcı"),
            ("Sensors", "Algılayıcılar"),
            ("Smart Clean is scanning…", "Akıllı Temizlik tarıyor…"),
            ("SMART health is not read yet: it needs UDisks2 or smartctl with authorization, which a later version adds.", "SMART sağlığı henüz okunmuyor: UDisks2 veya yetkili smartctl gerektirir; sonraki bir sürüm ekleyecek."),
            ("State", "Durum"),
            ("Storage", "Depolama"),
            ("Swap", "Takas"),
            ("Swap used %", "Kullanılan takas %"),
            ("System Monitor", "Sistem İzleyici"),
            ("Technology", "Teknoloji"),
            ("Temperature", "Sıcaklık"),
            ("Temperature at the driver's limit:", "Sıcaklık sürücünün sınırında:"),
            ("Temperature unavailable", "Sıcaklık bilgisi yok"),
            ("threads", "iş parçacığı"),
            ("Topology", "Topoloji"),
            ("Total received", "Toplam alınan"),
            ("Type", "Tür"),
            ("Unavailable", "Kullanılamıyor"),
            ("up", "açık kalma:"),
            ("Upload", "Yükleme"),
            ("USB storage", "USB depolama"),
            ("Utilization", "Kullanım"),
            ("utilization n/a", "kullanım bilgisi yok"),
            ("Value", "Değer"),
            ("virtual", "sanal"),
            ("Virtual disk", "Sanal disk"),
            ("VRAM", "VRAM"),
            ("W", "Y"),
            ("What the kernel and firmware report about this machine. Nothing here requires administrator access.", "Çekirdeğin ve ürün yazılımının bu makine hakkında bildirdikleri. Buradaki hiçbir şey yönetici erişimi gerektirmez."),
            ("Write", "Yazma"),
            ("Yes", "Evet"),
            ("zram device", "zram aygıtı"),
            ("Processes", "Süreçler"),
            ("Overview", "Genel Bakış"),
            ("Charging", "Şarj oluyor"),
            ("Discharging", "Deşarj oluyor"),
            ("Full", "Dolu"),
            ("Not charging", "Şarj olmuyor"),
            ("Laptop", "Dizüstü"),
            ("Tablet", "Tablet"),
            ("Server", "Sunucu"),
            ("1 s", "1 sn"),
            ("2 s", "2 sn"),
            ("5 s", "5 sn"),
            ("data", "veri"),
            ("RAM", "RAM'de"),
        ] {
            insert_once(&mut m, en, tr);
        }
        // END catalogue block: phase3-monitoring

        // BEGIN catalogue block: phase3-smart
        for (en, tr) in [
            ("Available spare", "Kullanılabilir yedek alan"),
            ("Bad sectors", "Bozuk sektörler"),
            ("Critical warnings", "Kritik uyarılar"),
            ("Data read / written", "Okunan / yazılan veri"),
            ("Disk SMART details are in Hardware & Health.", "Disk SMART ayrıntıları Donanım ve Sağlık bölümündedir."),
            ("Drive endurance used (vendor estimate):", "Sürücü dayanıklılığı kullanımı (üretici tahmini):"),
            ("Drive health unavailable", "Sürücü sağlığı okunamıyor"),
            ("Drive recorded media errors or bad sectors:", "Sürücü ortam hatası veya bozuk sektör kaydetti:"),
            ("Drive reports a critical condition:", "Sürücü kritik bir durum bildiriyor:"),
            ("Drive spare capacity at its threshold:", "Sürücü yedek alanı eşik değerinde:"),
            ("Failing", "Arızalı"),
            ("Last self-test", "Son kendi kendine test"),
            ("Media and data integrity errors", "Ortam ve veri bütünlüğü hataları"),
            ("No single health percentage is shown: drives do not report one. Self-tests are not started by TuxMaid in this version.", "Tek bir sağlık yüzdesi gösterilmez: sürücüler böyle bir değer bildirmez. Bu sürümde TuxMaid kendi kendine test başlatmaz."),
            ("Not available for this drive (USB bridge or virtual disk)", "Bu sürücü için kullanılamıyor (USB köprüsü veya sanal disk)"),
            ("Not read yet", "Henüz okunmadı"),
            ("Passed", "Başarılı"),
            ("Percentage used (vendor estimate)", "Kullanım yüzdesi (üretici tahmini)"),
            ("Power cycles / unsafe shutdowns", "Güç döngüsü / güvensiz kapanma"),
            ("Power-on hours", "Çalışma saati"),
            ("Remaining endurance (derived estimate)", "Kalan dayanıklılık (türetilmiş tahmin)"),
            ("SMART", "SMART"),
            ("SMART health (UDisks2)", "SMART sağlığı (UDisks2)"),
            ("SMART not supported", "SMART desteklenmiyor"),
            ("SMART overall assessment", "SMART genel değerlendirmesi"),
            ("threshold", "eşik"),
        ] {
            insert_once(&mut m, en, tr);
        }
        // END catalogue block: phase3-smart

        // BEGIN catalogue block: phase4-services
        for (en, tr) in [
            ("Conflicts with", "Çakıştığı birimler"),
            ("No journal entries visible to you.", "Size görünür günlük kaydı yok."),
            ("Reading systemd units…", "systemd birimleri okunuyor…"),
            ("Required by", "Gerektiren birimler"),
            ("Requires", "Gerektirdikleri"),
            ("Select a unit to see its state, dependencies and logs.", "Durumunu, bağımlılıklarını ve günlüklerini görmek için bir birim seçin."),
            ("Services", "Servisler"),
            ("Services are unavailable", "Servisler kullanılamıyor"),
            ("Show recent logs", "Son günlükleri göster"),
            ("Startup", "Başlangıç"),
            ("systemd services and timers. Every change is reviewed; essential services cannot be stopped.", "systemd servisleri ve zamanlayıcıları. Her değişiklik incelenir; temel servisler durdurulamaz."),
            ("units", "birim"),
            ("unit", "birim"),
            ("User", "Kullanıcı"),
            ("Wanted by", "İsteyen birimler"),
            ("Wants", "İstedikleri"),
            ("system message bus", "sistem mesaj yolu"),
            ("core systemd service", "temel systemd servisi"),
            ("authorization service", "yetkilendirme servisi"),
            ("user session manager", "kullanıcı oturum yöneticisi"),
            ("early boot service", "erken önyükleme servisi"),
            ("recovery service", "kurtarma servisi"),
            ("session message bus", "oturum mesaj yolu"),
            ("desktop session", "masaüstü oturumu"),
            ("audio and screen sharing", "ses ve ekran paylaşımı"),
            ("desktop portal", "masaüstü portalı"),
            ("credential agent", "kimlik bilgisi aracısı"),
            ("Can disrupt networking", "Ağ bağlantısını kesebilir"),
            ("Can disrupt logins", "Oturum açmayı engelleyebilir"),
            ("Can end the graphical session", "Grafik oturumu sonlandırabilir"),
            ("Can disrupt storage", "Depolamayı aksatabilir"),
            ("Can change booting", "Önyüklemeyi değiştirebilir"),
            ("Running", "Çalışan"),
            ("Timers", "Zamanlayıcılar"),
            ("Start", "Başlat"),
            ("Restart", "Yeniden başlat"),
            ("Enable", "Etkinleştir"),
            ("Disable", "Devre dışı bırak"),
            ("Start service", "Servisi başlat"),
            ("Stop service", "Servisi durdur"),
            ("Restart service", "Servisi yeniden başlat"),
            ("Enable at startup", "Başlangıçta etkinleştir"),
            ("Disable at startup", "Başlangıçta devre dışı bırak"),
            ("systemd asks for administrator authorization in your desktop's own dialog. TuxMaid never uses sudo.", "systemd, masaüstünüzün kendi penceresinde yönetici yetkisi ister. TuxMaid asla sudo kullanmaz."),
            ("Runs in your user session; no administrator authorization is needed.", "Kullanıcı oturumunuzda çalışır; yönetici yetkisi gerekmez."),
            ("Nothing is deleted. The opposite action restores the previous state.", "Hiçbir şey silinmez. Ters işlem önceki durumu geri getirir."),
            ("I understand this can disconnect the network, including remote sessions.", "Bunun uzak oturumlar dahil ağ bağlantısını kesebileceğini anlıyorum."),
            ("I understand this can end logins or prevent new ones.", "Bunun oturumları sonlandırabileceğini veya yeni oturum açmayı engelleyebileceğini anlıyorum."),
            ("I understand this can end the graphical session immediately.", "Bunun grafik oturumu hemen sonlandırabileceğini anlıyorum."),
            ("I understand this can detach or stop managing disks and volumes.", "Bunun diskleri ve birimleri ayırabileceğini veya yönetimini durdurabileceğini anlıyorum."),
            ("I understand this can change how the system boots.", "Bunun sistemin nasıl önyükleneceğini değiştirebileceğini anlıyorum."),
        ] {
            insert_once(&mut m, en, tr);
        }
        // END catalogue block: phase4-services

        // BEGIN catalogue block: phase4-startup
        for (en, tr) in [
            ("Add a program", "Program ekle"),
            ("All entries", "Tüm girdiler"),
            ("Command", "Komut"),
            ("Disabled", "Devre dışı"),
            ("Enabled", "Etkin"),
            ("No autostart entries.", "Otomatik başlatma girdisi yok."),
            ("Other desktops only", "Yalnızca diğer masaüstleri"),
            ("Programs your desktop starts at login (XDG autostart). System entries are disabled with a personal override, never edited.", "Masaüstünüzün oturum açılışında başlattığı programlar (XDG autostart). Sistem girdileri kişisel bir geçersiz kılma ile devre dışı bırakılır, asla düzenlenmez."),
            ("Startup Apps", "Otomatik Başlatma"),
            ("System, overridden by you", "Sistem, sizin tarafınızdan geçersiz kılındı"),
            ("This desktop", "Bu masaüstü"),
            ("Yours", "Sizin"),
            ("Disable at login", "Oturum açılışında devre dışı bırak"),
            ("Enable at login", "Oturum açılışında etkinleştir"),
            ("Add to startup", "Başlangıca ekle"),
            ("Sets Hidden=true in your own autostart directory; system files are never edited", "Kendi autostart klasörünüzde Hidden=true ayarlanır; sistem dosyaları asla düzenlenmez"),
            ("Clears Hidden and X-GNOME-Autostart-enabled in your autostart entry", "Autostart girdinizdeki Hidden ve X-GNOME-Autostart-enabled değerlerini temizler"),
            ("Your own autostart entry moves to the Trash", "Kendi autostart girdiniz Çöp Kutusu'na taşınır"),
            ("Creates a new entry in your autostart directory", "Autostart klasörünüzde yeni bir girdi oluşturur"),
            ("Takes effect at your next login. Nothing outside your autostart directory is changed.", "Bir sonraki oturum açılışınızda geçerli olur. Autostart klasörünüz dışında hiçbir şey değişmez."),
            ("The file is written atomically and only if it is still the one you reviewed.", "Dosya atomik olarak ve yalnızca hâlâ incelediğiniz dosyaysa yazılır."),
        ] {
            insert_once(&mut m, en, tr);
        }
        // END catalogue block: phase4-startup

        // BEGIN catalogue block: REVIEW_GUARD
        insert_once(
            &mut m,
            "Another review is open or running. Finish or cancel it, then try again.",
            "Başka bir inceleme açık veya çalışıyor. Önce onu tamamlayın ya da iptal edin, sonra yeniden deneyin.",
        );
        // END catalogue block: REVIEW_GUARD

        // BEGIN catalogue block: packages
        for (en, tr) in [
            ("Packages", "Paketler"),
            ("Installed packages, read from your distribution's own package manager. Read-only in this version: nothing is installed, removed or cleaned.", "Kurulu paketler, dağıtımınızın kendi paket yöneticisinden okunur. Bu sürümde yalnızca okunur: hiçbir şey kurulmaz, kaldırılmaz veya temizlenmez."),
            ("Reading the package database…", "Paket veritabanı okunuyor…"),
            ("No supported package manager was found (pacman, dpkg or rpm).", "Desteklenen bir paket yöneticisi bulunamadı (pacman, dpkg veya rpm)."),
            ("The package list could not be read", "Paket listesi okunamadı"),
            ("packages", "paket"),
            ("essential", "temel"),
            ("orphans", "sahipsiz"),
            ("Installed size reported by the package manager:", "Paket yöneticisinin bildirdiği kurulu boyut:"),
            ("Download cache:", "İndirme önbelleği:"),
            ("unavailable", "kullanılamıyor"),
            ("Installed on request", "İstekle kurulanlar"),
            ("Dependencies", "Bağımlılıklar"),
            ("Orphans", "Sahipsizler"),
            ("Essential", "Temel"),
            ("No package matches.", "Eşleşen paket yok."),
            ("installed on request", "istekle kuruldu"),
            ("dependency", "bağımlılık"),
            ("install reason not recorded", "kurulma nedeni kayıtlı değil"),
            ("orphan: nothing requires it", "sahipsiz: hiçbir paket gerektirmiyor"),
            ("size unknown", "boyut bilinmiyor"),
            ("part of the base system", "temel sistemin parçası"),
            ("an installed kernel", "kurulu bir çekirdek"),
            ("marked Essential by the distribution", "dağıtım tarafından Essential olarak işaretli"),
            ("required priority", "required önceliğinde"),
            ("protected by the package manager", "paket yöneticisi tarafından korunuyor"),
            ("core of the system", "sistemin çekirdek bileşeni"),
        ] {
            insert_once(&mut m, en, tr);
        }
        // END catalogue block: packages

        // BEGIN catalogue block: history-views
        insert_once(&mut m, "Operations", "İşlemler");
        // END catalogue block: history-views

        // BEGIN catalogue block: btrfs-allocation
        for (en, tr) in [
            ("Btrfs allocation", "Btrfs alan tahsisi"),
            ("used of", "kullanılıyor;"),
            ("allocated", "tahsisli"),
            ("on disk", "diskte"),
            ("Data", "Veri"),
            ("Metadata", "Üst veri"),
            ("Unallocated", "Tahsis edilmemiş"),
            ("Global reserve", "Genel rezerv"),
        ] {
            insert_once(&mut m, en, tr);
        }
        // END catalogue block: btrfs-allocation

        // BEGIN catalogue block: process-views
        for (en, tr) in [
            ("By app", "Uygulamaya göre"),
            ("Tree", "Ağaç"),
            ("List", "Liste"),
        ] {
            insert_once(&mut m, en, tr);
        }
        // END catalogue block: process-views

        // BEGIN catalogue block: cpu-history
        for (en, tr) in [
            ("CPU history", "CPU geçmişi"),
            ("peak", "en yüksek"),
            (
                "CPU history appears after the next samples.",
                "CPU geçmişi sonraki örneklerden sonra görünür.",
            ),
        ] {
            insert_once(&mut m, en, tr);
        }
        // END catalogue block: cpu-history

        // BEGIN catalogue block: managed-storage
        for (en, tr) in [
            ("Managed by other tools (read-only)", "Diğer araçların yönettiği alan (salt okunur)"),
            ("These tools clean their own storage. TuxMaid shows the figures and the command; it does not run it.", "Bu araçlar kendi alanlarını kendileri temizler. TuxMaid rakamları ve komutu gösterir; komutu çalıştırmaz."),
            ("in use", "kullanımda"),
            ("reclaimable", "geri kazanılabilir"),
            ("System journal (files this user can read)", "Sistem günlüğü (bu kullanıcının okuyabildiği dosyalar)"),
            ("Its size limit is SystemMaxUse= in journald.conf; `journalctl --vacuum-size` needs an administrator.", "Boyut sınırı journald.conf içindeki SystemMaxUse= ayarıdır; `journalctl --vacuum-size` yönetici gerektirir."),
            ("System journal unavailable", "Sistem günlüğü okunamadı"),
            ("Images", "İmajlar"),
            ("Containers", "Konteynerler"),
            ("Local Volumes", "Yerel birimler"),
            ("Build Cache", "Derleme önbelleği"),
        ] {
            insert_once(&mut m, en, tr);
        }
        // END catalogue block: managed-storage

        // BEGIN catalogue block: smart-selftest
        for (en, tr) in [
            ("Run short self-test", "Kısa öz testi çalıştır"),
            ("A self-test is running; refresh to see its result.", "Bir öz test çalışıyor; sonucunu görmek için yenileyin."),
            ("No single health percentage is shown: drives do not report one. A short self-test is started only after you review it; it reads but never writes your data.", "Tek bir sağlık yüzdesi gösterilmez: diskler böyle bir değer bildirmez. Kısa öz test ancak siz inceledikten sonra başlatılır; verilerinizi okur ama asla yazmaz."),
            ("Start short self-test", "Kısa öz testi başlat"),
            ("The drive tests itself for about two minutes; it reads but never writes your data", "Disk yaklaşık iki dakika kendini sınar; verilerinizi okur ama asla yazmaz"),
            ("UDisks2 asks for administrator authorization in your desktop's own dialog. The drive stays usable while the test runs; its result appears in Hardware & Health.", "UDisks2, masaüstünüzün kendi penceresinde yönetici yetkisi ister. Test sürerken disk kullanılabilir kalır; sonucu Donanım ve Sağlık sayfasında görünür."),
            ("Nothing is deleted or changed.", "Hiçbir şey silinmez veya değiştirilmez."),
        ] {
            insert_once(&mut m, en, tr);
        }
        // END catalogue block: smart-selftest

        // BEGIN catalogue block: temp-inspection
        for (en, tr) in [
            (
                "Old temporary item that no inspectable process uses",
                "İncelenebilen hiçbir sürecin kullanmadığı eski geçici öğe",
            ),
            ("Not inspectable", "İncelenemeyen süreçler"),
        ] {
            insert_once(&mut m, en, tr);
        }
        // END catalogue block: temp-inspection

        // BEGIN catalogue block: hosts-editor
        for (en, tr) in [
            ("Hosts", "Hosts dosyası"),
            ("Name-to-address entries in /etc/hosts. Edits change a draft; the exact difference is reviewed, then written with a backup after administrator authorization.", "/etc/hosts içindeki ad-adres kayıtları. Düzenlemeler bir taslağı değiştirir; tam fark incelenir, ardından yönetici yetkisiyle ve yedek alınarak yazılır."),
            ("Conflicting addresses for", "Çakışan adresler:"),
            ("Duplicate entry for", "Yinelenen kayıt:"),
            ("Line not understood (kept as is):", "Anlaşılamayan satır (olduğu gibi korunur):"),
            ("Edit", "Düzenle"),
            ("Edit entry", "Kaydı düzenle"),
            ("Add entry", "Kayıt ekle"),
            ("IPv4 or IPv6 address", "IPv4 veya IPv6 adresi"),
            ("Host names, separated by spaces", "Ana bilgisayar adları, boşlukla ayrılmış"),
            ("Comment (optional)", "Açıklama (isteğe bağlı)"),
            ("Apply to draft", "Taslağa uygula"),
            ("Add to draft", "Taslağa ekle"),
            ("Review changes", "Değişiklikleri incele"),
            ("Discard draft", "Taslağı at"),
            ("Previous versions saved by TuxMaid", "TuxMaid'in kaydettiği önceki sürümler"),
            ("Review restore", "Geri yüklemeyi incele"),
            ("Add line", "Satır ekle"),
            ("Remove line", "Satırı kaldır"),
            ("Name resolution changes for every program on this computer", "Bu bilgisayardaki her programın ad çözümlemesi değişir"),
            ("Your desktop asks for an administrator password. The file is written only if it is still exactly the one you reviewed.", "Masaüstünüz yönetici şifresi ister. Dosya yalnızca hâlâ incelediğinizle tıpatıp aynıysa yazılır."),
            ("The previous version is saved in /var/lib/tuxmaid/backups and can be restored from Hosts.", "Önceki sürüm /var/lib/tuxmaid/backups içine kaydedilir ve Hosts sayfasından geri yüklenebilir."),
        ] {
            insert_once(&mut m, en, tr);
        }
        // END catalogue block: hosts-editor

        // BEGIN catalogue block: package-cache
        for (en, tr) in [
            ("Review cache cleaning", "Önbellek temizliğini incele"),
            ("Remove from cache", "Önbellekten kaldır"),
            ("Downloaded package file that is not the installed version", "Kurulu sürüm olmayan indirilmiş paket dosyası"),
            ("Database of a repository that is no longer configured", "Artık yapılandırılmamış bir deponun veritabanı"),
            ("The list is the manager's own rule applied to the cache as it is now; nothing runs if the cache changes before you authorize.", "Liste, paket yöneticisinin kendi kuralının önbelleğin şu anki hâline uygulanmasıdır; onaylamadan önce önbellek değişirse hiçbir şey çalışmaz."),
        ] {
            insert_once(&mut m, en, tr);
        }
        // END catalogue block: package-cache

        // BEGIN catalogue block: package-removal
        for (en, tr) in [
            ("Remove…", "Kaldır…"),
            ("Review removal of these orphans", "Bu sahipsiz paketlerin kaldırılmasını incele"),
            ("Uninstall package", "Paketi kaldır"),
            ("Uninstall packages", "Paketleri kaldır"),
            ("No other installed package needs it (checked by the package manager)", "Başka hiçbir kurulu paket buna ihtiyaç duymuyor (paket yöneticisi denetledi)"),
            ("Reinstalling restores the programs; configuration changes you made may be kept or removed depending on the package manager.", "Yeniden kurmak programları geri getirir; yaptığınız yapılandırma değişiklikleri paket yöneticisine göre korunabilir veya kaldırılabilir."),
            ("I understand these packages are uninstalled and programs that use them may stop working.", "Bu paketlerin kaldırılacağını ve onları kullanan programların çalışmayı durdurabileceğini anlıyorum."),
        ] {
            insert_once(&mut m, en, tr);
        }
        // END catalogue block: package-removal

        // BEGIN catalogue block: maintenance-actions
        for (en, tr) in [
            ("Review build cache removal", "Derleme önbelleği kaldırmasını incele"),
            ("Review shrinking to", "Küçültmeyi incele:"),
            ("Remove Docker build cache", "Docker derleme önbelleğini kaldır"),
            ("Remove unused build cache", "Kullanılmayan derleme önbelleğini kaldır"),
            ("Docker keeps cache that a running build uses; images, containers and volumes are not touched", "Docker, çalışan bir derlemenin kullandığı önbelleği korur; imajlara, konteynerlere ve birimlere dokunulmaz"),
            ("Docker's own command removes the build cache it reports as unused. The next build may take longer.", "Docker'ın kendi komutu kullanılmadığını bildirdiği derleme önbelleğini kaldırır. Sonraki derleme daha uzun sürebilir."),
            ("The size is what Docker reported as reclaimable when this review was made.", "Boyut, bu inceleme yapılırken Docker'ın geri kazanılabilir olarak bildirdiği değerdir."),
            ("Shrink the system journal", "Sistem günlüğünü küçült"),
            ("Vacuum archived journal files", "Arşivlenmiş günlük dosyalarını temizle"),
            ("Oldest archived log files go first; the files journald is writing to are never removed", "Önce en eski arşivlenmiş günlük dosyaları gider; journald'ın yazdığı dosyalar asla kaldırılmaz"),
            ("journalctl --vacuum-size runs with administrator authorization. Older log entries can no longer be read afterwards.", "journalctl --vacuum-size yönetici yetkisiyle çalışır. Sonrasında eski günlük kayıtları artık okunamaz."),
            ("The size shown is what this user can read; the system total can be larger, and journald decides which archived files reach the target.", "Gösterilen boyut bu kullanıcının okuyabildiğidir; sistem toplamı daha büyük olabilir ve hedefe hangi arşiv dosyalarıyla ulaşılacağına journald karar verir."),
        ] {
            insert_once(&mut m, en, tr);
        }
        // END catalogue block: maintenance-actions

        // BEGIN catalogue block: repositories
        for (en, tr) in [
            ("Installed packages", "Kurulu paketler"),
            ("Repositories", "Depolar"),
            (
                "Signature checking is OFF for this repository",
                "Bu depo için imza denetimi KAPALI",
            ),
            ("Signature setting not reported", "İmza ayarı bildirilmiyor"),
            ("Signatures checked", "İmzalar denetleniyor"),
            ("Signatures optional", "İmzalar isteğe bağlı"),
            ("distribution repository", "dağıtım deposu"),
            ("priority", "öncelik"),
            ("Disable…", "Devre dışı bırak…"),
            ("Enable…", "Etkinleştir…"),
            (
                "Signature checking is off: TuxMaid never enables this repository",
                "İmza denetimi kapalı: TuxMaid bu depoyu asla etkinleştirmez",
            ),
            ("Enable repository", "Depoyu etkinleştir"),
            ("Disable repository", "Depoyu devre dışı bırak"),
            (
                "Packages from it can be installed and updated afterwards; its signing key is not imported or trusted by TuxMaid",
                "Sonrasında bu depodan paket kurulabilir ve güncellenebilir; imzalama anahtarı TuxMaid tarafından içe aktarılmaz veya güvenilir sayılmaz",
            ),
            (
                "Nothing is uninstalled; packages from it stop receiving updates until it is enabled again",
                "Hiçbir şey kaldırılmaz; bu depodaki paketler depo yeniden etkinleştirilene kadar güncelleme almaz",
            ),
            (
                "The package manager's own command runs with administrator authorization. The previous configuration file is kept in /var/lib/tuxmaid/backups.",
                "Paket yöneticisinin kendi komutu yönetici yetkisiyle çalışır. Önceki yapılandırma dosyası /var/lib/tuxmaid/backups içinde saklanır.",
            ),
            (
                "This repository's file does not say whether signatures are checked; the manager's global setting applies.",
                "Bu deponun dosyası imzaların denetlenip denetlenmediğini belirtmiyor; paket yöneticisinin genel ayarı geçerlidir.",
            ),
            (
                "No package is installed, removed or downloaded.",
                "Hiçbir paket kurulmaz, kaldırılmaz veya indirilmez.",
            ),
        ] {
            insert_once(&mut m, en, tr);
        }
        // END catalogue block: repositories

        // BEGIN catalogue block: packages-description
        insert_once(
            &mut m,
            "Installed packages and repositories, read from your distribution's own package manager. Removal and cache cleaning are reviewed first and carried out by the package manager itself; nothing is installed.",
            "Kurulu paketler ve depolar, dağıtımınızın kendi paket yöneticisinden okunur. Kaldırma ve önbellek temizliği önce incelenir ve paket yöneticisinin kendisi tarafından yapılır; hiçbir şey kurulmaz.",
        );
        // END catalogue block: packages-description

        // BEGIN catalogue block: package-details
        for (en, tr) in [
            ("Updates", "Güncellemeler"),
            ("Flatpak and Snap", "Flatpak ve Snap"),
            ("Depends on", "Bağımlılıkları"),
            ("Needed by", "Bunu gerektiren paketler"),
            (
                "System changes are turned off: TuxMaid's privileged helper is not installed by a package. Everything can still be viewed.",
                "Sistem değişiklikleri kapalı: TuxMaid'in yetkili yardımcısı bir paketle kurulmamış. Her şey yine de görüntülenebilir.",
            ),
            ("Change /etc/hosts", "/etc/hosts dosyasını değiştir"),
            ("Short self-test", "Kısa öz test"),
            ("Clean the download cache", "İndirme önbelleğini temizle"),
            ("Optional for", "İsteğe bağlı olarak kullananlar"),
            ("URL", "URL"),
            ("License", "Lisans"),
            ("Packager", "Paketleyen"),
            ("Install reason", "Kurulma nedeni"),
            ("Validated by", "Doğrulayan"),
            ("Maintainer", "Bakımcı"),
            ("Section", "Bölüm"),
            ("Vendor", "Sağlayıcı"),
            ("none", "yok"),
            ("new", "yeni"),
            ("runtime", "çalışma ortamı"),
            ("runtimes", "çalışma ortamı"),
            ("applications", "uygulama"),
            ("updates listed", "güncelleme listelendi"),
            ("Read again", "Yeniden oku"),
            ("Metadata last refreshed:", "Üst veri en son yenilendi:"),
            ("Flatpak is not installed.", "Flatpak kurulu değil."),
            ("Snap is not installed.", "Snap kurulu değil."),
            (
                "Read from the package manager's metadata already on this computer; TuxMaid never refreshes it and never installs updates. Use your distribution's updater to upgrade.",
                "Paket yöneticisinin bu bilgisayarda zaten bulunan üst verisinden okunur; TuxMaid onu asla yenilemez ve güncelleme kurmaz. Yükseltmek için dağıtımınızın güncelleyicisini kullanın.",
            ),
            (
                "Arch-based systems are upgraded as a whole (pacman -Syu); updating single packages is a partial upgrade and is not supported.",
                "Arch tabanlı sistemler bir bütün olarak yükseltilir (pacman -Syu); tek tek paket güncellemek kısmi yükseltmedir ve desteklenmez.",
            ),
            (
                "Flatpak and Snap applications are listed only; remove them with their own tools or your software center.",
                "Flatpak ve Snap uygulamaları yalnızca listelenir; onları kendi araçlarıyla veya yazılım merkezinizle kaldırın.",
            ),
        ] {
            insert_once(&mut m, en, tr);
        }
        // END catalogue block: package-details

        // BEGIN catalogue block: snapshots
        for (en, tr) in [
            ("Snapshots", "Anlık Görüntüler"),
            (
                "Btrfs subvolumes and Snapper snapshots, created and deleted only through Snapper. Nothing is rolled back.",
                "Btrfs alt birimleri ve Snapper anlık görüntüleri; yalnızca Snapper ile oluşturulur ve silinir. Hiçbir şey geri alınmaz.",
            ),
            ("Btrfs subvolumes", "Btrfs alt birimleri"),
            ("Delete…", "Sil…"),
            ("Description of the new snapshot", "Yeni anlık görüntünün açıklaması"),
            ("No Snapper configuration was found.", "Snapper yapılandırması bulunamadı."),
            (
                "Nothing is read until you ask: your desktop will request an administrator password.",
                "Siz istemedikçe hiçbir şey okunmaz: masaüstünüz yönetici parolası isteyecek.",
            ),
            ("Read snapshots", "Anlık görüntüleri oku"),
            ("Review snapshot creation", "Anlık görüntü oluşturmayı incele"),
            (
                "Timeshift is installed: its snapshots are managed by Timeshift and are never changed here.",
                "Timeshift kurulu: anlık görüntülerini Timeshift yönetir ve burada asla değiştirilmez.",
            ),
            ("cleanup:", "temizleme:"),
            ("default", "varsayılan"),
            ("mounted at", "bağlama noktası"),
            ("read-only", "salt okunur"),
            ("the current system", "geçerli sistem"),
            ("the running system", "çalışan sistem"),
            ("the default boot snapshot", "varsayılan önyükleme anlık görüntüsü"),
            ("marked important", "önemli olarak işaretli"),
            ("Create snapshot", "Anlık görüntü oluştur"),
            ("Delete snapshot", "Anlık görüntüyü sil"),
            (
                "Snapper creates it and removes it later by its number cleanup rule",
                "Snapper oluşturur ve daha sonra numara temizleme kuralına göre kaldırır",
            ),
            (
                "snapper create runs with administrator authorization. A new snapshot shares data with the subvolume and grows as files change.",
                "snapper create yönetici yetkisiyle çalışır. Yeni anlık görüntü verileri alt birimle paylaşır ve dosyalar değiştikçe büyür.",
            ),
            (
                "Snapper deletes it; the running system, the default boot snapshot and important snapshots are refused",
                "Snapper siler; çalışan sistem, varsayılan önyükleme anlık görüntüsü ve önemli anlık görüntüler reddedilir",
            ),
            (
                "snapper delete runs with administrator authorization, only if the snapshot still has the reviewed date and description.",
                "snapper delete yönetici yetkisiyle, yalnızca anlık görüntü hâlâ incelenen tarih ve açıklamaya sahipse çalışır.",
            ),
            (
                "Space is released when no other snapshot shares the data.",
                "Alan, veriyi başka bir anlık görüntü paylaşmadığında serbest kalır.",
            ),
            (
                "I understand this snapshot is deleted for good and cannot be used to go back to this state.",
                "Bu anlık görüntünün kalıcı olarak silindiğini ve bu duruma geri dönmek için artık kullanılamayacağını anlıyorum.",
            ),
        ] {
            insert_once(&mut m, en, tr);
        }
        // END catalogue block: snapshots

        // Explanations of application-owned result and error messages (U6). The original message
        // follows each explanation as a technical detail.
        for (en, tr) in [
            ("Technical details", "Teknik ayrıntı"),
            ("Operation partially completed.", "İşlem kısmen tamamlandı."),
            ("Partially completed", "Kısmen tamamlandı"),
            ("Show module names", "Modül adlarını göster"),
            ("Hide module names", "Modül adlarını gizle"),
            ("Preparing the review…", "İnceleme hazırlanıyor…"),
            (
                "TuxMaid records every file in the selected folders, so that only what you review can be removed. Large folders take a moment.",
                "TuxMaid, yalnızca incelediğiniz şeyin kaldırılabilmesi için seçili klasörlerdeki her dosyayı kaydediyor. Büyük klasörler biraz zaman alır.",
            ),
            (
                "The review preparation was cancelled.",
                "İnceleme hazırlığı iptal edildi.",
            ),
            ("kept (added or changed after the review)", "korundu (incelemeden sonra eklendi ya da değişti)"),
            (
                "Partly done: everything in the review was removed. Files added or changed after the review were kept, with the folders that hold them.",
                "Kısmen yapıldı: incelemedeki her şey silindi. İncelemeden sonra eklenen ya da değişen dosyalar, onları içeren klasörlerle birlikte korundu.",
            ),
            (
                "The item changed while it was being removed and was kept, unchanged, under a temporary name next to it. Rename it back if you need it.",
                "Öğe silinirken değişti ve hemen yanında geçici bir adla, değişmeden korundu. Gerekirse eski adına geri çevirin.",
            ),
            (
                "The item was already gone; nothing was done.",
                "Öğe zaten yoktu; hiçbir şey yapılmadı.",
            ),
            (
                "The item changed since the scan. Scan again and review it again.",
                "Öğe taramadan sonra değişti. Yeniden tarayın ve yeniden inceleyin.",
            ),
            (
                "Authorization was cancelled or the password was not accepted; nothing was changed.",
                "Yetkilendirme iptal edildi ya da parola kabul edilmedi; hiçbir şey değiştirilmedi.",
            ),
            (
                "The action was not authorized: the password dialog was closed, the system's policy refused it, or no authentication agent is running. Nothing was changed.",
                "İşleme yetki verilmedi: parola penceresi kapatıldı, sistemin ilkesi reddetti ya da çalışan bir kimlik doğrulama aracısı yok. Hiçbir şey değiştirilmedi.",
            ),
            (
                "The package manager is busy; nothing was removed. Try again when it has finished.",
                "Paket yöneticisi meşgul; hiçbir şey kaldırılmadı. İşi bittiğinde yeniden deneyin.",
            ),
            (
                "It changed after the review, so it was left untouched. Review it again.",
                "İncelemeden sonra değiştiği için dokunulmadı. Yeniden inceleyin.",
            ),
            (
                "It changed while it was being removed; it was put back and nothing was removed.",
                "Silinirken değişti; yerine geri kondu ve hiçbir şey silinmedi.",
            ),
            (
                "This item was not part of the review; nothing was changed.",
                "Bu öğe incelemede yoktu; hiçbir şey değiştirilmedi.",
            ),
            (
                "Another filesystem is mounted inside this folder, so nothing was removed.",
                "Bu klasörün içine başka bir dosya sistemi bağlı olduğu için hiçbir şey silinmedi.",
            ),
            (
                "Part of this item belongs to another user, so nothing was removed.",
                "Bu öğenin bir kısmı başka bir kullanıcıya ait olduğu için hiçbir şey silinmedi.",
            ),
            (
                "This filesystem cannot prove that files are unchanged since the review, so permanent deletion is refused here. Moving to the Trash is still possible.",
                "Bu dosya sistemi dosyaların incelemeden beri değişmediğini kanıtlayamıyor; bu yüzden burada kalıcı silme reddedilir. Çöp Kutusuna taşımak yine de mümkün.",
            ),
            (
                "The folder is nested too deeply to remove safely; nothing was removed.",
                "Klasör güvenle silinemeyecek kadar derin; hiçbir şey silinmedi.",
            ),
            (
                "The folder holds too many entries to review one by one; nothing was removed.",
                "Klasörde tek tek incelenemeyecek kadar çok öğe var; hiçbir şey silinmedi.",
            ),
            (
                "Done, but its History record could not be written. Restore it from the file manager if needed.",
                "Yapıldı, ancak Geçmiş kaydı yazılamadı. Gerekirse dosya yöneticisinden geri yükleyin.",
            ),
            (
                "The item was deleted, but its Trash information file remains; the file manager may show a stale entry.",
                "Öğe silindi, ancak Çöp Kutusu bilgi dosyası kaldı; dosya yöneticisi eski bir kayıt gösterebilir.",
            ),
            (
                "The backup could not be written, so nothing was changed.",
                "Yedek yazılamadığı için hiçbir şey değiştirilmedi.",
            ),
            (
                "Some items could not be removed; the others were removed.",
                "Bazı öğeler silinemedi; diğerleri silindi.",
            ),
            (
                "The package version changed after the review; nothing was removed.",
                "Paket sürümü incelemeden sonra değişti; hiçbir şey kaldırılmadı.",
            ),
            (
                "Close the application first, then try again.",
                "Önce uygulamayı kapatın, sonra yeniden deneyin.",
            ),
        ] {
            insert_once(&mut m, en, tr);
        }
        // END catalogue block: message explanations

        m
    });

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_trash_and_deselection_read_the_same_everywhere_in_turkish() {
        // Building the table stops on a key with two different translations (debug builds).
        assert!(!TRANSLATIONS_TR.is_empty());
        assert_eq!(
            translate("Deselect All", Language::Turkish),
            "Seçimi Kaldır"
        );
        assert_eq!(translate("Clear all", Language::Turkish), "Seçimi Kaldır");
        for (english, turkish) in TRANSLATIONS_TR.iter() {
            assert!(
                !turkish.to_lowercase().contains("sepet"),
                "\"{english}\" calls the Trash \"Çöp Sepeti\": {turkish}"
            );
        }
    }

    #[test]
    fn turkish_catalog_never_falls_back_to_english() {
        for key in [
            "Smart Clean",
            "Memory & CPU",
            "Move to Trash",
            "Authorize & Execute",
            "Cookies, sessions, history and site data are never selected.",
            "Kept copy",
            "Partial total",
            "Subtotal",
            "Measuring…",
            "Folder sizes include their subfolders. Each listing counts shared hard links once, so tiles are shares of this folder and are not a guarantee of reclaimable space.",
            "Partial",
            "Not measured",
            "Also in this folder",
            "Entries without a drawn rectangle are listed here.",
            "No file sizes to draw yet. Open a folder from the list below.",
            "Local Processing",
            "Scans and cleanup run locally on this computer.",
            "Home Storage",
            "Protected System Services Locked",
            "This System",
            "Show in Folder",
            "Safety Review",
            "Reversible via Trash",
            "Permanent Action",
            "Token active",
            "Trash-First Recovery",
            "Cookies Preserved",
            "All Subtabs Selected",
            "Volume Space",
            "Source Code Untouched",
            "Size-First SHA-256 Hashing",
            "Restore to Original Path",
            "Appearance & Language",
        ] {
            assert_ne!(translate(key, Language::Turkish), key);
        }
    }

    #[test]
    fn scan_progress_stages_and_units_are_localized() {
        for key in [
            "Scanning storage...",
            "Scanning User Caches",
            "Scanning Browser Caches",
            "Scanning Installer Files",
            "Scanning Developer Tools",
            "Scanning Trash",
            "Scanning Temporary Files",
            "Scan Complete",
            "Browsers",
            "Downloads and Desktop",
            "Cargo, npm, pip, Go, Gradle and more",
            "Scanning Thumbnails",
            "Scanning Package Caches",
            "Scanning Crash Reports",
            "Finding project folders",
            "Measuring project artifacts",
            "Reading duplicate candidates...",
            "Hashing duplicate candidates...",
            "folders",
            "entries",
        ] {
            assert_ne!(
                translate(key, Language::Turkish),
                key,
                "every scan progress string needs a Turkish entry: {key}"
            );
        }
    }

    #[test]
    fn project_purge_scope_text_describes_artifact_contents_not_skipped_artifacts() {
        let (english, turkish) = TRANSLATIONS_TR
            .iter()
            .find(|(key, _)| key.starts_with("Your home folder is searched recursively"))
            .map(|(key, value)| (*key, *value))
            .expect("the Project Purge scope text must be catalogued");
        assert!(
            !english.contains("generated artifacts are skipped"),
            "generated artifacts are the results, not skipped paths"
        );
        assert!(
            english.contains("artifact contents are not searched"),
            "the scope text must say artifact contents are not searched for nested projects"
        );
        assert!(
            english.contains("Root access is never used") && !english.contains("macOS"),
            "the Linux scope text must not mention macOS and must rule out root access"
        );
        assert!(
            !turkish.contains("üretilmiş çıktılar atlanır") && turkish.contains("Root"),
            "the Turkish entry must describe the same scope without claiming artifacts are skipped"
        );
    }

    #[test]
    fn local_processing_notice_promises_no_network_access() {
        let local = translate(
            "Scans and cleanup run locally on this computer.",
            Language::English,
        );
        let network = translate(
            "TuxMaid sends nothing over the network. Available updates are read from metadata your package manager already downloaded; TuxMaid never refreshes it.",
            Language::English,
        );
        assert!(!local.to_lowercase().contains("mac"));
        assert!(
            network.contains("sends nothing over the network"),
            "the notice must promise that nothing leaves the computer"
        );
        assert!(
            network.contains("never refreshes"),
            "update listing must be described as offline, since it is"
        );
        assert_ne!(translate(network, Language::Turkish), network);
    }
}
