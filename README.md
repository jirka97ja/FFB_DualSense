# DualSense FFB v2.8.2

Nativní aplikace v jazyce **Rust** pro Windows (`dualsense-ffb-studio.exe` + vlastní grafický instalátor `DualSenseFFB_v2.8.2_Setup.exe` bez PowerShellu), která promění ovladač **Sony DualSense (USB)** v 16bitový Force Feedback virtuální závodní volant (`vJoy` + `HidHide`) s 3D gyroskopickým snímáním na kouli, adaptivními triggery s tepelnou ochranou a telemetrickými LEDkami.

## Novinky a opravy ve v2.8.2

1. **Oprava DirectInput FFB telemetrie, LEDek a vibrací (*Quickdrive*, *WRC 9* a všechny DirectInput FFB hry):**
   - Opraveno 16bitové `WORD` two's complement dekódování záporných FFB parametrů z `vJoyInterface.dll` (`63536 -> -2000` místo oříznutí na `+10000`), které v *Quickdrive* dříve zmrazilo adaptivní sledování tuhosti volantu a přepínalo LEDky pouze na polohu plynového pedálu.
   - Přidána podpora `Constant Force` (`ET_CONST`), vysokofrekvenčního zvlnění povrchu (`constant_ripple`) a 6stupňové setrvačné syntézy otáček pro *WRC 9* a další DirectInput simulátory + automatické oživení LEDek a haptiky u jakékoliv hry posílající FFB pakety na `vJoy #1`.
   - Katalog rozšířen na **27 vestavěných závodních her** (přidány *WRC 7 / 8 / 9 / 10 / Generations*, *DiRT 4*, *GRID Legends*, *Forza Motorsport*, *Forza Horizon 4*) a profily *Automobilista 2* / *Project CARS 2* nastaveny na plný 100% rozsah osy X (`540° full_lock`) pro snadné přiřazení v menu hry.

2. **Auto-nastavení volantu ve hrách – Beta (`src/auto_game_config.rs`) + Rychlé přiřazení os:**
   - **Otevřené konfigurace:** Automaticky přepíná *ACC* (`controls.json -> carControllerMode = 0` + migrace staré osy `Y` na `Rz`/`Z`), *Assetto Corsa* (`controls.ini -> INPUT_METHOD=WHEEL`) a povoluje lokální UDP telemetrii pro *DiRT Rally 2.0*, *DiRT 4* a *EA SPORTS WRC* (vždy se zálohou `.dsffb_bak`, pouze když hra neběží).
   - **FFB-ověřený trezor profilů volantu (`wheel_vault/`):** U her s šifrovaným binárním `.sav` profilem (*Automobilista 2*, *Project CARS 2*, *WRC 8–Generations*) si aplikace po prvním FFB-ověřeném přepnutí na volant ve hře uloží binární profil do trezoru a automaticky jej obnoví, pokud jej aktualizace hry nebo odpojení USB resetuje zpět na klávesnici.
   - **Rychlé přiřazení os (`Volant L`, `Volant P`, `Plyn Rz`, `Brzda Z`)** na kartě **Volant** pro přiřazení os ve hře jedním kliknutím.

3. **Přímé `.exe` soubory v GitHub Releases (`Assets`):**
   - Přidán GitHub Actions workflow (`.github/workflows/release.yml`), který ke každému vydání automaticky kompiluje a přikládá **`DualSenseFFB_vX.Y.Z_Setup.exe`** i **`dualsense-ffb-studio.exe`** přímo do sekce **Assets** na GitHubu.

## Sjednocené osy `vJoy #1` (bez samovolného skrolování menu)

- **Volant (řízení):** `Osa X` (`1..32768`, střed `16384`)
- **Plyn (`R2`):** `Osa Rz` (`1..32768`)
- **Brzda (`L2`):** `Osa Z` (`1..32768`)
- **Osy `Y`, `Rx`, `Ry`:** trvale zamknuté na středu `16384` (`0.0`), POV vypnuté (`-p 0`)

## Sestavení

```bash
./scripts/build_windows_installer.sh
```
