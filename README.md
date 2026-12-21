# DualSense FFB v2.8.0

Nativní aplikace v jazyce **Rust** pro Windows (`dualsense-ffb-studio.exe` + vlastní grafický instalátor `DualSenseFFB_v2.8.0_Setup.exe` bez PowerShellu), která promění ovladač **Sony DualSense (USB)** v 16bitový Force Feedback virtuální závodní volant (`vJoy` + `HidHide`) s 3D gyroskopickým snímáním na kouli, adaptivními triggery s tepelnou ochranou a telemetrickými LEDkami.

## Novinky ve v2.8.0

1. **Parametrický katalog 18+ závodních her + vlastní `custom_games.json`:**
   - Podpora her je sjednocena do deklarativního JSON katalogu (`assets/games_builtin.json`), který mapuje hry na univerzální telemetrické a FFB drivery (`kunos_shm`, `madness_shm`, `codemasters_f1_udp`, `outgauge_udp`, `directinput_ffb`) a rozložení os (`directinput_wheel`, `godot_sdl_triggers`, `mouse_kb`).
   - **Vestavěných 18 her v katalogu:** *Assetto Corsa Competizione*, *Assetto Corsa*, *Assetto Corsa EVO*, *Quickdrive*, *Automobilista 2*, *Project CARS 2*, *F1 25*, *F1 24*, *F1 23*, *BeamNG.drive* (OutGauge UDP `:4444` + FFB), *Euro Truck Simulator 2*, *American Truck Simulator*, *DiRT Rally 2.0*, *EA SPORTS WRC*, *Le Mans Ultimate*, *RaceRoom Racing Experience*, *rFactor 2*, *Forza Horizon 5*.
   - **Chytré zakládání profilů na vyžádání:** Čistá instalace zakládá pouze profily pro ACC, zatímco profily ostatních her z katalogu se do levého sloupce přidají automaticky až ve chvíli, kdy hru aplikace najde nainstalovanou na Steamu nebo ji poprvé spustíš.
   - **Uživatelské rozšíření bez kompilace:** Ve složce `%AppData%\DualSenseFFB\DualSenseFFBStudioV2\custom_games.json` (tlačítko **Složka dat** v Nastavení) lze přidat libovolnou další hru zadáním `.exe`, driveru a výchozího úhlu volantu.

2. **Automatické aktualizace přes GitHub Releases + upozornění v horní liště:**
   - Napojeno na repozitář [`jirka97ja/FFB_DualSense`](https://github.com/jirka97ja/FFB_DualSense).
   - Při spuštění aplikace tiše na pozadí ověří nejnovější GitHub Release (lze přepnout v **Nastavení -> Kontrolovat aktualizace při startu**; offline stav tiše ignoruje).
   - Jakmile vyjde nová verze, v horní liště se rozsvítí tlačítko **`Aktualizace vX.Y.Z`**, které na jedno kliknutí stáhne a spustí nový grafický instalátor `DualSenseFFB_vX.Y.Z_Setup.exe` v režimu tiché aktualizace.

3. **Nativní Export a Import nastavení i jednotlivých profilů:**
   - V okně **Nastavení -> Záloha a profily** přibyla tlačítka **`Exportovat vše`**, **`Exportovat profil`** a **`Importovat`** využívající nativní Win32 souborové dialogy (`comdlg32.dll`, 0 % PowerShellu).
   - Chytrý import sám rozpozná, zda načítáš jeden sdílený profil (bezpečně jej přidá do levého sloupce bez přepsání ostatních profilů), nebo kompletní zálohu celé aplikace.

## Sestavení

```bash
./scripts/build_windows_installer.sh
```
