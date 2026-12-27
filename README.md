# DualSense FFB v2.8.1

Nativní aplikace v jazyce **Rust** pro Windows (`dualsense-ffb-studio.exe` + vlastní grafický instalátor `DualSenseFFB_v2.8.1_Setup.exe` bez PowerShellu), která promění ovladač **Sony DualSense (USB)** v 16bitový Force Feedback virtuální závodní volant (`vJoy` + `HidHide`) s 3D gyroskopickým snímáním na kouli, adaptivními triggery s tepelnou ochranou a telemetrickými LEDkami.

## Opravy ve v2.8.1 (Konec skrolování menu a duplikace v AMS2, Quickdrive i ACC)

1. **Sjednocené osy vJoy bez samovolného skrolování menu (`0 %` drift v menu):**
   - Osy **`Y`**, **`Rx`** a **`Ry`** jsou nyní napříč všemi hrami i na ploše trvale zamknuté na neutrálním středu **`16384` (`0.0`)** a POV kloboučky jsou vypnuté (`-p 0`), takže žádné menu (*Automobilista 2*, *Quickdrive*, *Assetto Corsa Competizione*, *F1 25*) už nikdy samo neskroluje.
   - Jednotné mapování 16bitového volantu `vJoy #1` pro všechny hry:
     - **Volant (řízení):** `Osa X` (`1..32768`, střed `16384`)
     - **Plyn (`R2`):** `Osa Rz` (`1..32768`)
     - **Brzda (`L2`):** `Osa Z` (`1..32768`)

2. **Plné trvalé skrytí DualSense v `HidHide` (`HID\` + `USB\`) + odpojení otevřeného Steam/SDL handlu:**
   - Automaticky skrývá jak `HID\VID_054C...`, tak kořenový `USB\VID_054C...` kontejner DualSense, nevypíná `--cloak-on` při zavření aplikace (takže běžící `steam.exe` neuchvátí ovladač při startu PC) a jednorázově restartuje PnP uzel (`pnputil /restart-device`), aby Steam okamžitě pustil starý handle bez vypojování USB kabelu.
   - Automaticky nastavuje `SDL_JOYSTICK_HIDAPI_PS5=0`, aby hry v Godot 4 / SDL (*Quickdrive*) neotevíraly fyzický DualSense napřímo mimo `vJoy`.

## Novinky řady v2.8

1. **Parametrický katalog 18+ závodních her + vlastní `custom_games.json`:**
   - Podpora her je sjednocena do deklarativního JSON katalogu (`assets/games_builtin.json`), který mapuje hry na univerzální telemetrické a FFB drivery (`kunos_shm`, `madness_shm`, `codemasters_f1_udp`, `outgauge_udp`, `directinput_ffb`).
   - **Vestavěných 18 her v katalogu:** *Assetto Corsa Competizione*, *Assetto Corsa*, *Assetto Corsa EVO*, *Quickdrive*, *Automobilista 2*, *Project CARS 2*, *F1 25*, *F1 24*, *F1 23*, *BeamNG.drive* (OutGauge UDP `:4444` + FFB), *Euro Truck Simulator 2*, *American Truck Simulator*, *DiRT Rally 2.0*, *EA SPORTS WRC*, *Le Mans Ultimate*, *RaceRoom Racing Experience*, *rFactor 2*, *Forza Horizon 5*.
   - **Uživatelské rozšíření bez kompilace:** Ve složce `%AppData%\DualSenseFFB\DualSenseFFBStudioV2\custom_games.json` lze přidat libovolnou další hru.

2. **Automatické aktualizace přes GitHub Releases (`jirka97ja/FFB_DualSense`) + Export/Import profilů:**
   - Tichá kontrola aktualizací při startu + tlačítko **`Aktualizace vX.Y.Z`** v horní liště.
   - Nativní Win32 **`Exportovat vše`**, **`Exportovat profil`** a **`Importovat`** v **Nastavení -> Záloha a profily**.

## Sestavení

```bash
./scripts/build_windows_installer.sh
```
