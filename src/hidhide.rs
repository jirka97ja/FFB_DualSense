use std::path::{Path, PathBuf};
use std::process::Command;

/// Správce HidHide Input Firewallu proti duplikaci fyzického DualSense ve hrách (ACC / Steam)
pub struct HidHideGuard {
    cli_path: Option<PathBuf>,
    pub is_installed: bool,
    pub is_cloaking_active: bool,
    pub status_message: String,
}

impl HidHideGuard {
    pub fn new() -> Self {
        let cli_path = Self::find_hidhide_cli();
        let is_installed = cli_path.is_some();
        let status_message = if is_installed {
            "HidHide nalezen – připraven skrýt fyzický DualSense před hrou.".to_string()
        } else {
            "HidHide nenalezen – nainstaluj HidHide pro 100% zamezení duplikace vstupů.".to_string()
        };

        Self {
            cli_path,
            is_installed,
            is_cloaking_active: false,
            status_message,
        }
    }

    pub fn find_hidhide_cli() -> Option<PathBuf> {
        let candidates = [
            r"C:\Program Files\Nefarius Software Solutions\HidHide\x64\HidHideCLI.exe",
            r"C:\Program Files\Nefarius Software Solutions\HidHide\HidHideCLI.exe",
        ];
        for c in candidates {
            let p = PathBuf::from(c);
            if p.exists() {
                return Some(p);
            }
        }
        None
    }

    pub fn refresh_installation_status(&mut self) {
        self.cli_path = Self::find_hidhide_cli();
        self.is_installed = self.cli_path.is_some();
    }

    /// Přidá naši `.exe` na whitelist HidHide a zapne skrytí fyzického DualSense před ostatními procesy
    pub fn enable_dualsense_cloak(&mut self, hid_device_path: Option<&str>) -> Result<(), String> {
        let Some(ref cli) = self.cli_path else {
            return Err("HidHideCLI.exe není nainstalován.".to_string());
        };

        // 1. Whitelist naší vlastní binárky, abychom nepřestali vidět ovladač my sami!
        if let Ok(exe_path) = std::env::current_exe() {
            if let Some(exe_str) = exe_path.to_str() {
                let _ = run_cli_silent(cli, &["--app-reg", exe_str]);
            }
        }

        // 2. Povolení režimu whitelistu (ne-invazivní filtr)
        let _ = run_cli_silent(cli, &["--inv-off"]);

        // 3. Pokud známe instanci DualSense, zaregistrujeme ji ke skrytí
        if let Some(dev_path) = hid_device_path {
            if let Some(instance_id) = convert_hid_path_to_instance_id(dev_path) {
                let _ = run_cli_silent(cli, &["--dev-gaming", &instance_id]);
                let _ = run_cli_silent(cli, &["--dev-hide", &instance_id]);
            }
        }

        // 4. Aktivace filtrování
        run_cli_silent(cli, &["--cloak-on"])?;
        self.is_cloaking_active = true;
        self.status_message =
            "Aktivní: Fyzický DualSense je skrytý před ACC/Steamem (0% duplikace).".to_string();
        Ok(())
    }

    /// Bezpečně vypne skrytí ovladače (při ukončení programu nebo vypnutí přepínače)
    pub fn disable_cloak(&mut self) {
        if let Some(ref cli) = self.cli_path {
            let _ = run_cli_silent(cli, &["--cloak-off"]);
        }
        self.is_cloaking_active = false;
        if self.is_installed {
            self.status_message = "HidHide připraven (skrytí momentálně vypnuto).".to_string();
        }
    }
}

impl Drop for HidHideGuard {
    fn drop(&mut self) {
        if self.is_cloaking_active {
            self.disable_cloak();
        }
    }
}

/// Převede Windows HID cestu `\\?\hid#vid_054c&pid_0ce6...#{guid}` na Device Instance ID `HID\VID_054C&PID_0CE6...`
pub fn convert_hid_path_to_instance_id(hid_path: &str) -> Option<String> {
    let trimmed = hid_path
        .trim_start_matches(r"\\?\")
        .trim_start_matches(r"\\.\");
    let without_guid = if let Some(idx) = trimmed.rfind("#{") {
        &trimmed[..idx]
    } else {
        trimmed
    };
    let converted = without_guid.replace('#', "\\").to_ascii_uppercase();
    if converted.contains("VID_054C") {
        Some(converted)
    } else {
        None
    }
}

fn run_cli_silent(cli: &Path, args: &[&str]) -> Result<(), String> {
    let mut cmd = Command::new(cli);
    cmd.args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let status = cmd.status().map_err(|e| e.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("HidHideCLI skončil s kódem {:?}", status.code()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_hid_path_to_instance_id_conversion() {
        let sample =
            r"\\?\hid#vid_054c&pid_0ce6&mi_03#8&1a2b3c4d&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}";
        let inst = convert_hid_path_to_instance_id(sample).unwrap();
        assert_eq!(inst, r"HID\VID_054C&PID_0CE6&MI_03\8&1A2B3C4D&0&0000");
    }
}
