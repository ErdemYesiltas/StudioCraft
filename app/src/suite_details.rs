type Feature = (&'static str, &'static str);

pub fn features(id: &str) -> &'static [Feature] {
    match id {
        "anicraft" => &[
            ("Zaman çizelgesi ve anahtar kareler", "Katmanları kare kare düzenle. Önceki ve sonraki kareleri yarı saydam göstererek hareketi kontrol et."),
            ("Hareket ve şekil geçişleri", "Anahtar kareler arasındaki hareketi hız eğrileriyle ayarla. Vektör şekillerini birbirine dönüştür."),
            ("Vektör çizimi ve semboller", "Kalem, şekil, metin ve Bézier araçlarını kullan. Sembolleri ve iç içe zaman çizelgelerini yeniden kullan."),
            ("İçe ve dışa aktarma", "FLA ve XFL dosyalarını aç, SVG içe aktar. PNG kareleri, GIF, sprite sheet ve Lottie dışa aktar. WebM ve MP4 için FFmpeg gerekir."),
        ],
        "photocraft" => &[
            ("Katmanlar ve maskeler", "Görsel düzenlemelerini katmanlara ayır. Maskelerle değişikliğin uygulanacağı alanı belirle."),
            ("Tahribatsız düzenleme", "Orijinal görsele dokunmadan ayar katmanlarını ve efektleri değiştir."),
            ("Yerel seçim araçları", "Görüntü alanlarını cihaz üzerinde çalışan seçim araçlarıyla ayır."),
        ],
        "vectorcraft" => &[
            ("Vektör çizimi", "Bézier yolları çiz ve kontrol noktalarını tek tek düzenle."),
            ("Şekil işlemleri", "Şekilleri birleştir, kesiştir ve birbirinden çıkar."),
            ("Efektler ve vektörleştirme", "Düzenlenebilir efektler uygula ve raster görselleri vektör çizimine dönüştür."),
        ],
        "filmcraft" => &[
            ("Çok kanallı montaj", "Klipleri zaman çizelgesinde kare hassasiyetinde kes ve sırala."),
            ("Renk düzenleme", "Görüntü renklerini ayarla ve video analiz göstergelerinden takip et."),
            ("Efekt ve ses", "Efektleri anahtar karelerle değiştir ve ses kanallarını düzenle."),
        ],
        "lightcraft" => &[
            ("Fotoğraf arşivi", "Fotoğraflarını albümlerde topla ve puanlayarak seçkiler oluştur."),
            ("RAW işleme", "Pozlamayı, renkleri ve tonları kaynak fotoğrafı koruyarak ayarla."),
            ("Bölgesel ayarlar", "Maske ve degradelerle fotoğrafın belirli bölgelerini ayrı düzenle."),
        ],
        "pdfcraft" => &[
            ("Okuma ve arama", "PDF’leri görüntüle ve belge içinde metin ara."),
            ("Sayfa yönetimi", "PDF’leri birleştir, böl veya seçili sayfaları ayır."),
            ("Belge koruması", "Uygulamanın PDF güvenlik araçlarından yararlan."),
        ],
        "effectcraft" => &[
            ("Katmanlı kompozisyon", "Metin, şekil ve diğer katmanları bir araya getirip zaman içinde canlandır."),
            ("Anahtar kareler ve ifadeler", "Animasyon eğrilerini düzenle ve özellikleri ifadelerle bağla."),
            ("Görsel efektler ve 3B", "Efektleri birleştir. 3B sahnelerde kamera, ışık ve gölge kullan."),
        ],
        "designcraft" => &[
            ("Sayfa düzeni", "Yayınlar için metin kutuları, sütunlar ve sayfalardan oluşan düzenler oluştur."),
            ("Tipografi", "Metni biçimlendir ve yazıyı görsellerin etrafına akıt."),
            ("Baskıya hazırlık", "Belgeyi baskı için PDF olarak dışa aktar."),
        ],
        "figcraft" => &[
            ("Otomatik yerleşim", "Arayüz öğelerini yeniden boyutlanabilen düzenlerde grupla."),
            ("Bileşenler ve varyantlar", "Tekrarlanan tasarımları bileşenlere dönüştür ve farklı durumlar oluştur."),
            ("Etkileşimli prototip", "Ekranları bağlantılarla birleştirip geçişleri önizle."),
        ],
        "wordcraft" => &[
            ("Belge yazımı", "Paragrafları, stilleri ve tabloları kullanarak belge oluştur."),
            ("Dosya uyumluluğu", "DOCX belgelerini aç, düzenle ve kaydet."),
            ("İnceleme araçları", "Yorum ekle ve izlenen değişiklikleri incele."),
        ],
        "soundcraft" => &[
            ("Çok kanallı düzenleme", "Ses kliplerini zaman çizelgesinde düzenle ve kanallara ayır."),
            ("Miks", "Kanal seviyelerini, yönlendirmeleri ve efektleri ayarla."),
            ("Otomasyon", "Ses seviyesi ve diğer parametreleri kayıt boyunca değiştir."),
        ],
        "deckcraft" => &[
            ("Slayt düzeni", "Metin, görseller ve şekillerle sunum oluştur."),
            ("Sunum modu", "Hazırladığın slaytları izleyiciye sun."),
            ("Dosya alışverişi", "Sunum dosyalarını diğer araçlarla paylaşmak üzere içe veya dışa aktar."),
        ],
        "cadcraft" => &[
            ("Teknik çizim", "Çizgiler ve geometrilerle hassas çizimler oluştur."),
            ("Çizim araçları", "Katmanları, ölçülendirmeyi ve teknik çizim komutlarını kullan."),
            ("CAD dosyaları", "Desteklenen CAD dosyalarını açarak mevcut çizimler üzerinde çalış."),
        ],
        "gridcraft" => &[
            ("Hesap tabloları", "Verileri çalışma sayfalarında düzenle ve hücreleri biçimlendir."),
            ("Formüller", "Hücrelere dayalı hesaplamalar oluştur."),
            ("Dosya uyumluluğu", "Desteklenen elektronik tablo dosyalarını aç ve kaydet."),
        ],
        "texturecraft" => &[
            ("3B doku boyama", "Doku katmanlarını 3B model veya UV görünümü üzerinde düzenle."),
            ("Yüzey haritaları", "Modelden yüzey haritaları üret ve malzemelerine bağla."),
            ("Dışa aktarma", "Doku setlerini oyun veya 3B üretim araçlarında kullanmak için dışa aktar."),
        ],
        "materialcraft" => &[
            ("Düğüm grafiği", "Düğümleri bağlayarak prosedürel yüzeyler oluştur."),
            ("Canlı önizleme", "Parametre değişikliklerini 2B ve 3B önizlemelerde takip et."),
        ],
        "craft-anything-web" => &[
            ("Yerel dosya inceleme", "Bir dosya seçerek türünü ve temel özelliklerini incele."),
            ("Dosyayı doğrulama", "Dosyanın boyutunu ve SHA-256 özetini görüntüle."),
        ],
        "craft-anything" => &[
            ("Yazılım inceleme", "Dosyaları ve projeleri inceleyip yapılarına ilişkin bulguları topla."),
            ("Proje geliştirme", "Bulgulardan yararlanarak yeni bir proje oluştur veya mevcut çalışmayı geliştir."),
            ("Kontrol", "Oluşturulan projenin davranışını doğrulama adımlarından geçir."),
        ],
        "solidcraft" => &[
            ("Eskiz ve kısıtlar", "Ölçüler ve geometrik ilişkilerle parametrik eskizler oluştur."),
            ("Katı modelleme", "Eskizlerden üretilebilir 3B parçalar geliştir ve model özelliklerini düzenle."),
            ("Dosya alışverişi", "Desteklenen CAD dosyalarını içe ve dışa aktar."),
        ],
        "mailcraft" => &[
            ("E-posta", "Posta kutularını ve iletilerini yönet."),
            ("Takvim ve kişiler", "Etkinlikleri ve kişi bilgilerini aynı uygulamada düzenle."),
            ("Dosyalar", "Uygulamanın dosya ve ek yönetimi araçlarını kullan."),
        ],
        _ => &[],
    }
}
