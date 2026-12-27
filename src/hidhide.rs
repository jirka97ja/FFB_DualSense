use crate::driver_installer::{
    apply_hidhide_cloak_current_proc, disable_hidhide_cloak_current_proc,
    elevate_self_for_hidhide_cloak, find_hidhide_cli_exe, query_hidhide_live_state,
};
#[cfg(test)]
use crate::driver_installer::{
    convert_hid_path_to_instance_id, extract_dualsense_instance_ids_from_text,
};
use std::path::PathBuf;

/// Správce HidHide Input Firewallu proti duplikaci fyzického DualSense ve hrách (ACC / AMS2 / Quickdrive / Steam)
/// Poznámka: HidHide záměrně NEVYPÍNÁME při zavření aplikace (žádné `--cloak-off` v `Drop`),
/// aby běžící `steam.exe` při příštím startu PC neuchvátil otevřený handle na DualSense ještě před spuštěním aplikace.
pub struct HidHideGuard {
    cli_path: Option<PathBuf>,
    pub is_installed: bool,
    pub is_cloaking_active: bool,
    pub status_message: String,
}

impl HidHideGuard {
    pub fn new() -> Self {
        let mut s = Self {
            cli_path: None,
            is_installed: false,
            is_cloaking_active: false,
            status_message: String::new(),
        };
        s.refresh_installation_status();
        s
    }

    pub fn find_hidhide_cli() -> Option<PathBuf> {
        find_hidhide_cli_exe()
    }

    pub fn refresh_installation_status(&mut self) {
        self.cli_path = find_hidhide_cli_exe();
        self.is_installed = self.cli_path.is_some();
        if self.is_installed {
            let curr_exe = std::env::current_exe().ok();
            if let Some(st) = query_hidhide_live_state(curr_exe.as_deref(), None) {
                self.is_cloaking_active = st.is_fully_protected();
            } else {
                self.is_cloaking_active = false;
            }
            self.status_message = if self.is_cloaking_active {
                "Aktivní: Fyzický DualSense je trvale skrytý před hrami i Steamem (0% duplikace)."
                    .to_string()
            } else {
                "HidHide nalezen – připraven skrýt fyzický DualSense před hrou.".to_string()
            };
        } else {
            self.is_cloaking_active = false;
            self.status_message =
                "HidHide nenalezen – nainstaluj HidHide pro 100% zamezení duplikace vstupů."
                    .to_string();
        }
    }

    /// Ověří, že je aktuálně připojený USB port DualSense skutečně zapsaný v HidHide, aplikace na whitelistu a `--cloak-on` zapnutý
    pub fn verify_device_protected(&mut self, hid_device_path: Option<&str>) -> bool {
        if !self.is_installed {
            self.is_cloaking_active = false;
            return false;
        }
        let curr_exe = std::env::current_exe().ok();
        let protected = query_hidhide_live_state(curr_exe.as_deref(), hid_device_path)
            .map(|st| st.is_fully_protected())
            .unwrap_or(false);
        self.is_cloaking_active = protected;
        if protected {
            self.status_message =
                "Aktivní: Fyzický DualSense je trvale skrytý před hrami i Steamem (0% duplikace)."
                    .to_string();
        }
        protected
    }

    /// Přidá naši `.exe` na whitelist HidHide, skryje HID i USB kontejner DualSense a v případě nového skrytí
    /// jednorázově restartuje PnP uzel (`pnputil /restart-device`), aby běžící `steam.exe` pustil starý otevřený handle.
    pub fn enable_dualsense_cloak(
        &mut self,
        hid_device_path: Option<&str>,
        force_steam_handle_refresh: bool,
    ) -> Result<(), String> {
        if !self.is_installed {
            return Err("HidHideCLI.exe není nainstalován.".to_string());
        }

        let curr_exe = std::env::current_exe().ok();
        let before =
            query_hidhide_live_state(curr_exe.as_deref(), hid_device_path).unwrap_or_default();
        if !force_steam_handle_refresh && before.is_fully_protected() {
            self.is_cloaking_active = true;
            self.status_message =
                "Aktivní: Fyzický DualSense je trvale skrytý před hrami i Steamem (0% duplikace)."
                    .to_string();
            return Ok(());
        }

        let cli_res =
            apply_hidhide_cloak_current_proc(curr_exe.as_deref(), hid_device_path, false);

        let need_pnp_handle_drop =
            force_steam_handle_refresh || !before.cloak_on || !before.dualsense_hidden;
        if need_pnp_handle_drop || cli_res.is_err() {
            let elev_res = elevate_self_for_hidhide_cloak(true, hid_device_path);
            let now_protected = query_hidhide_live_state(curr_exe.as_deref(), hid_device_path)
                .map(|st| st.is_fully_protected())
                .unwrap_or(false);
            if !now_protected {
                if let Err(e) = cli_res {
                    return Err(e);
                }
                if let Err(e) = elev_res {
                    return Err(e);
                }
            }
        }

        self.is_cloaking_active = true;
        self.status_message =
            "Aktivní: Fyzický DualSense je trvale skrytý před hrami i Steamem (0% duplikace)."
                .to_string();
        Ok(())
    }

    /// Vypne skrytí ovladače (pouze na výslovné přání uživatele přepínačem v Nastavení nebo při odinstalaci)
    pub fn disable_cloak(&mut self) {
        if self.is_installed && disable_hidhide_cloak_current_proc().is_err() {
            let _ = elevate_self_for_hidhide_cloak(false, None);
        }
        self.is_cloaking_active = false;
        if self.is_installed {
            self.status_message = "HidHide připraven (skrytí momentálně vypnuto).".to_string();
        }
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

    #[test]
    fn test_extract_dualsense_hid_and_usb_instances_from_dev_gaming_json() {
        let sample_json = r#"[
          {
            "friendlyName": "Wireless Controller",
            "devices": [
              {
                "deviceInstancePath": "HID\\VID_054C&PID_0CE6&MI_03\\7&2B8E1122&0&0000",
                "baseContainerDeviceInstancePath": "USB\\VID_054C&PID_0CE6\\5&11223344&0&2"
              }
            ]
          }
        ]"#;
        let ids = extract_dualsense_instance_ids_from_text(sample_json);
        assert_eq!(
            ids,
            vec![
                r"HID\VID_054C&PID_0CE6&MI_03\7&2B8E1122&0&0000".to_string(),
                r"USB\VID_054C&PID_0CE6\5&11223344&0&2".to_string(),
            ]
        );
    }
}
