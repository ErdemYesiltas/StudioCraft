# StudioCraft davranışları

## macOS prototipi

**Uygulama kütüphanesi** içinden WordCraft, VectorCraft, EffectCraft, SoundCraft, Spine Studio ve Craft Anything Web StudioCraft sekmesinde açılır. Eklenen web adresleri ve yerel HTML dosyaları da sekmede açılır. Yalnızca yerel Mac sürümü bulunan uygulamalar kendi pencerelerinde çalışır.

Proje kökünü **Proje klasörü seç** düğmesiyle değiştir. Paketle gelen editörlerin dosya panelleri bu klasörden başlar. Proje dosyasını açtığında StudioCraft dosyayı seçilen Craft editörüne gönderir. Bir sekme arka plandayken paylaşılan görünüm alanından gizlenir ve kapatılana kadar oturumunu korur.

Paketi kaynak koddan oluşturmak için Mac’te, Rust ve Xcode araçlarıyla `./app/package-macos.sh` komutunu çalıştır. Betik sabitlenmiş Craft sürümlerinin SHA-256 özetlerini denetler ve yerel olarak imzalanmış uygulamayı ve ZIP dosyasını `dist/` dizinine yazar.

## AI çalışma alanı

- **Sohbet** Ollama, LM Studio, OpenAI veya OpenAI uyumlu bir sunucuya bağlanır. Modeli elle yazabilir veya **Modelleri getir** ile sunucudan alabilirsin.
- **Görsel** ve **Ses** OpenAI uyumlu API ile PNG ve metinden konuşma çıktısı üretir. İki alan da ComfyUI iş akışı çalıştırabilir.
- **Video** ve **3B model** yerel ya da HTTPS üzerinden ulaşılan bir ComfyUI sunucusu kullanır. API biçiminde JSON olarak dışa aktarılan akışta tek bir pozitif metin girişi otomatik seçilir. Özel akışlarda istemi alacak düğüm girişine `{{prompt}}` yaz. Video için bir video kaydetme düğümü, 3B için **Save 3D Model** gibi dosya kaydeden bir düğüm kullan.
- Çıktılar seçili proje klasöründeki `ai-*` alt klasörüne kaydedilir. Bağlantılar, anahtarlar ve sohbet geçmişi oturum boyunca bellekte tutulur. OpenAI için `OPENAI_API_KEY` de kullanılabilir.
- Araç çağırmayı destekleyen sohbet modelleri dosyaları listeleme, araç açma ve proje dosyasını seçili araçla açma işlemlerini önerebilir. **Uygula** işlemi StudioCraft içinde yürütür.

LM Studio için **Developer** bölümünden yerel sunucuyu başlat, ardından StudioCraft’ta **LM Studio → Modelleri getir** yolunu izle. Varsayılan adres `http://127.0.0.1:1234/v1`. ComfyUI için **Desktop · 8000** ve **Yerel · 8188** adres kısayolları bulunur. **Bağlantıyı denetle** ile sunucuyu, cihazı ve kuyruğu kontrol edebilirsin.

## Craft Suite

**Uygulama kütüphanesi**, Mac’e kurulu paketleri ve ArtCraft Launcher’ın kayıtlı konumlarını tarar. Kurulu uygulamaları açabilir, stüdyoya ekleyebilir, Finder’da gösterebilir veya Çöp Sepeti’ne taşıyabilirsin.

Kararlı macOS sürümleri ArtCraft’ın imzalı kataloğundan gelir. StudioCraft yeni uygulamaları `~/Applications` içine kurar ve mevcut uygulamaları kendi konumlarında günceller. DMG özeti, paket kimliği, yayıncı imzası ve macOS Gatekeeper sonucu doğrulanır. Güncelleme sırasında uygulamanın kapalı ve kurulum konumunun yazılabilir olması gerekir.

## ArtCraft Launcher incelemesi

Adresler özgün Mac uygulamasının arm64 dilimine aittir. Craft Anything sözde kodu yerleşik çözücüyle üretti. Ghidra paketi bu makinede çalışan bir decompiler içermiyordu.

| Davranış | Kaynak | StudioCraft uygulaması |
| --- | --- | --- |
| Mac uygulamasını sistem açıcıyla ayrı süreçte başlat | `open_app`, `0x100218c60`, ev_2f66e15b8c0bcb08cc5220b413a37f9f8a0a1d414d0cb6984a81f81968f57f8e | Sistem açıcı uygulamayı veya seçilmiş bir belgeyi açar. Stüdyo sekmesi uygulamaya dönüş kontrolünü gösterir. |
| Kurulum ile başlatma ayrı eylemlerdir | `actions_in`, `0x1002de000`, ev_687aaeb9685693bf20459bfbd94ea864271b1fe266bded798cb40b8926188e34 | Kütüphane, indirme veya güncelleme ve kurulu aracı açma için ayrı düğmeler sunar. |
| Katalog imzalı bir yayın kullanır | `load_once` çağrısı, `0x100175af0`, ev_d3db9375b6d78e98f60941293499d750f6760dacd27fb67e741ce8d5e2ae0920 | Craft Suite imzalı ArtCraft kataloğunu denetler ve doğrulanmış macOS paketlerini indirir. |
| Kurucu platform varlığına, sürüme ve pakete bakar | `install_at_with_profile`, `0x10020d540`, ev_1e649ede5152e0a3d258e6dad5462c035f13ee2b0e769ab9e59ec36024b89325 | StudioCraft, kararlı ve uyumlu DMG’yi doğrular. Kurulu uygulamalar paket kimliği ve kayıtlı kurulum konumlarıyla bulunur. |
| Çalışma alanı araçları ve seçili sekmeyi yerelde saklar | StudioCraft isteği, özgün başlatıcının davranışı olarak tahmin edilmedi | Her stüdyo kendi araç listesine, açık sekmelerine, notlarına ve proje klasörüne sahiptir. |
| Gömülebilir içerik stüdyo penceresinde açılır | StudioCraft isteği, özgün başlatıcının davranışı olarak tahmin edilmedi | Mac üzerinde HTTPS, yerel HTTP ve yerel HTML araçları WebKit görünümünde çalışır. |
| Ekran yakalama 120. karede istenir | Kullanıcının doğrulama isteği | Arayüz arka planda yeniden çizilir ve egui pencere görüntüsünü PNG olarak kaydeder. |
