use serde::Deserialize;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
#[cfg(windows)]
use std::thread;
#[cfg(windows)]
use std::time::Duration;

#[derive(Debug, Clone)]
pub enum DriverInstallProgress {
    Idle,
    Running { step_message: String },
    Completed {
        summary: String,
        reboot_recommended: bool,
    },
    Failed(String),
}

impl Default for DriverInstallProgress {
    fn default() -> Self {
        Self::Idle
    }
}

#[derive(Debug, Deserialize)]
struct GithubReleaseAsset {
    name: String,
    browser_download_url: String,
}

#[derive(Debug, Deserialize)]
struct GithubReleaseResp {
    assets: Vec<GithubReleaseAsset>,
}

const VJOY_FALLBACK_URL: &str =
    "https://github.com/jshafer817/vJoy/releases/download/v2.1.9.1/vJoySetup.exe";
const HIDHIDE_FALLBACK_URL: &str =
    "https://github.com/nefarius/HidHide/releases/download/v1.5.230.0/HidHide_1.5.230_x64.exe";

pub fn is_vjoy_dll_present() -> bool {
    Path::new(r"C:\Program Files\vJoy\x64\vJoyInterface.dll").exists()
        || Path::new(r"C:\Program Files (x86)\vJoy\x64\vJoyInterface.dll").exists()
}

pub fn find_vjoy_config_exe() -> Option<PathBuf> {
    let candidates = [
        r"C:\Program Files\vJoy\x64\vJoyConfig.exe",
        r"C:\Program Files (x86)\vJoy\x64\vJoyConfig.exe",
    ];
    candidates
        .into_iter()
        .map(PathBuf::from)
        .find(|p| p.exists())
}

pub fn find_hidhide_cli_exe() -> Option<PathBuf> {
    let candidates = [
        r"C:\Program Files\Nefarius Software Solutions\HidHide\x64\HidHideCLI.exe",
        r"C:\Program Files\Nefarius Software Solutions\HidHide\HidHideCLI.exe",
    ];
    candidates
        .into_iter()
        .map(PathBuf::from)
        .find(|p| p.exists())
}

pub fn is_hidhide_cli_present() -> bool {
    find_hidhide_cli_exe().is_some()
}

fn set_step(state: &Arc<Mutex<DriverInstallProgress>>, msg: impl Into<String>) {
    if let Ok(mut g) = state.lock() {
        *g = DriverInstallProgress::Running {
            step_message: msg.into(),
        };
    }
}

/// Stáhne chybějící ovladače (vJoy / HidHide) s živým ukazatelem MB do `%TEMP%\DualSenseFFB_Drivers`
pub fn download_driver_installers(
    need_vjoy: bool,
    need_hidhide: bool,
    mut on_progress: impl FnMut(&str, f32),
) -> Result<(Option<PathBuf>, Option<PathBuf>), String> {
    let work_dir = std::env::temp_dir().join("DualSenseFFB_Drivers");
    fs::create_dir_all(&work_dir)
        .map_err(|e| format!("Nelze vytvořit dočasnou složku pro ovladače: {e}"))?;

    let mut vjoy_installer_path: Option<PathBuf> = None;
    let mut hidhide_installer_path: Option<PathBuf> = None;

    if need_vjoy {
        on_progress("Vyhledávám nejnovější podepsaný ovladač vJoy...", 0.05);
        let url = resolve_github_exe_asset(&[
            "https://api.github.com/repos/jshafer817/vJoy/releases/latest",
            "https://api.github.com/repos/BrunnerInnovation/vJoy/releases/latest",
        ])
        .unwrap_or_else(|| VJOY_FALLBACK_URL.to_string());

        let dest = work_dir.join("vJoySetup.exe");
        let dl_res = download_file_streaming(&url, &dest, |done, total| {
            let mb = done as f64 / (1024.0 * 1024.0);
            if let Some(tot) = total.filter(|&t| t > 0) {
                let tot_mb = tot as f64 / (1024.0 * 1024.0);
                let frac = (done as f32 / tot as f32).clamp(0.0, 1.0);
                on_progress(
                    &format!(
                        "Stahuji ovladač vJoy: {mb:.1} / {tot_mb:.1} MB ({:.0} %)...",
                        frac * 100.0
                    ),
                    0.05 + frac * 0.40,
                );
            } else {
                on_progress(&format!("Stahuji ovladač vJoy: {mb:.1} MB..."), 0.25);
            }
        });

        if dl_res.is_err() {
            download_file_streaming(VJOY_FALLBACK_URL, &dest, |done, total| {
                let mb = done as f64 / (1024.0 * 1024.0);
                let frac = total
                    .filter(|&t| t > 0)
                    .map(|t| (done as f32 / t as f32).clamp(0.0, 1.0))
                    .unwrap_or(0.5);
                on_progress(
                    &format!("Stahuji ovladač vJoy (záložní zdroj): {mb:.1} MB..."),
                    0.05 + frac * 0.40,
                );
            })
            .map_err(|e| format!("Stažení ovladače vJoy selhalo: {e}"))?;
        }
        vjoy_installer_path = Some(dest);
    }

    if need_hidhide {
        on_progress("Vyhledávám ovladač HidHide Input Firewall...", 0.48);
        let url =
            resolve_github_exe_asset(&["https://api.github.com/repos/nefarius/HidHide/releases/latest"])
                .unwrap_or_else(|| HIDHIDE_FALLBACK_URL.to_string());

        let dest = work_dir.join("HidHideSetup.exe");
        let dl_res = download_file_streaming(&url, &dest, |done, total| {
            let mb = done as f64 / (1024.0 * 1024.0);
            if let Some(tot) = total.filter(|&t| t > 0) {
                let tot_mb = tot as f64 / (1024.0 * 1024.0);
                let frac = (done as f32 / tot as f32).clamp(0.0, 1.0);
                on_progress(
                    &format!(
                        "Stahuji ovladač HidHide: {mb:.1} / {tot_mb:.1} MB ({:.0} %)...",
                        frac * 100.0
                    ),
                    0.50 + frac * 0.35,
                );
            } else {
                on_progress(&format!("Stahuji ovladač HidHide: {mb:.1} MB..."), 0.65);
            }
        });

        if dl_res.is_err() {
            download_file_streaming(HIDHIDE_FALLBACK_URL, &dest, |done, total| {
                let mb = done as f64 / (1024.0 * 1024.0);
                let frac = total
                    .filter(|&t| t > 0)
                    .map(|t| (done as f32 / t as f32).clamp(0.0, 1.0))
                    .unwrap_or(0.5);
                on_progress(
                    &format!("Stahuji ovladač HidHide (záložní zdroj): {mb:.1} MB..."),
                    0.50 + frac * 0.35,
                );
            })
            .map_err(|e| format!("Stažení ovladače HidHide selhalo: {e}"))?;
        }
        hidhide_installer_path = Some(dest);
    }

    Ok((vjoy_installer_path, hidhide_installer_path))
}

/// Přímá tichá instalace a konfigurace ovladačů v procesu s právy správce (NULOVÝ PowerShell, NULOVÉ cmd okno!)
pub fn run_direct_driver_install_as_admin(
    vjoy_exe: Option<&Path>,
    hidhide_exe: Option<&Path>,
    vjoy_id: u32,
    whitelist_app_exe: Option<&Path>,
    mut on_step: impl FnMut(&str),
) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;

        if let Some(vj) = vjoy_exe.filter(|p| p.exists()) {
            on_step("Instaluji ovladač virtuálního volantu vJoy...");
            let _ = std::process::Command::new(vj)
                .args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"])
                .creation_flags(CREATE_NO_WINDOW)
                .status()
                .map_err(|e| format!("Nelze spustit instalátor vJoy: {e}"))?;
            thread::sleep(Duration::from_millis(900));
        }

        if let Some(vjoy_cfg) = find_vjoy_config_exe() {
            on_step("Konfiguruji vJoy Zařízení #1 (16-bit DirectInput FFB volant, 6 os, 24 tlačítek)...");
            let _ = std::process::Command::new(&vjoy_cfg)
                .args(["Enable", "on"])
                .creation_flags(CREATE_NO_WINDOW)
                .status();
            thread::sleep(Duration::from_millis(500));

            let dev_str = vjoy_id.max(1).to_string();
            let _ = std::process::Command::new(&vjoy_cfg)
                .args([
                    &dev_str, "-f", "-a", "X", "Y", "Z", "Rx", "Ry", "Rz", "-b", "24", "-e",
                    "all",
                ])
                .creation_flags(CREATE_NO_WINDOW)
                .status();
            thread::sleep(Duration::from_millis(500));
        }

        if let Some(hh) = hidhide_exe.filter(|p| p.exists()) {
            on_step("Instaluji ovladač HidHide Input Firewall...");
            let _ = std::process::Command::new(hh)
                .args(["/exenoui", "/qn", "REBOOT=ReallySuppress"])
                .creation_flags(CREATE_NO_WINDOW)
                .status()
                .map_err(|e| format!("Nelze spustit instalátor HidHide: {e}"))?;
            thread::sleep(Duration::from_millis(900));

            if !is_hidhide_cli_present() {
                let _ = std::process::Command::new(hh)
                    .args(["/passive", "REBOOT=ReallySuppress"])
                    .creation_flags(CREATE_NO_WINDOW)
                    .status();
                thread::sleep(Duration::from_millis(600));
            }
        }

        if let (Some(cli), Some(app_exe)) = (find_hidhide_cli_exe(), whitelist_app_exe) {
            if app_exe.exists() {
                on_step("Registruji DualSense FFB Studio na whitelist HidHide...");
                let exe_str = app_exe.to_string_lossy().to_string();
                let _ = std::process::Command::new(&cli)
                    .args(["--app-reg", &exe_str])
                    .creation_flags(CREATE_NO_WINDOW)
                    .status();
                let _ = std::process::Command::new(&cli)
                    .arg("--inv-off")
                    .creation_flags(CREATE_NO_WINDOW)
                    .status();
            }
        }

        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = (vjoy_exe, hidhide_exe, vjoy_id, whitelist_app_exe);
        on_step("Přeskakuji instalaci ovladačů (mimo Windows)...");
        Err("Automatická instalace Windows ovladačů běží pouze na Windows.".to_string())
    }
}

/// Zpracuje interní argumenty `--elevated-driver-setup` při povýšení samotné binárky přes Win32 UAC (bez PowerShellu!)
pub fn try_handle_elevated_cli_args(args: &[String]) -> Option<i32> {
    if !args.iter().any(|a| a == "--elevated-driver-setup") {
        return None;
    }

    let mut vjoy_id = 1u32;
    let mut vjoy_exe: Option<PathBuf> = None;
    let mut hidhide_exe: Option<PathBuf> = None;
    let mut whitelist_exe: Option<PathBuf> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--vjoy-id" if i + 1 < args.len() => {
                vjoy_id = args[i + 1].parse::<u32>().unwrap_or(1);
                i += 1;
            }
            "--vjoy-exe" if i + 1 < args.len() => {
                vjoy_exe = Some(PathBuf::from(&args[i + 1]));
                i += 1;
            }
            "--hidhide-exe" if i + 1 < args.len() => {
                hidhide_exe = Some(PathBuf::from(&args[i + 1]));
                i += 1;
            }
            "--whitelist-exe" if i + 1 < args.len() => {
                whitelist_exe = Some(PathBuf::from(&args[i + 1]));
                i += 1;
            }
            _ => {}
        }
        i += 1;
    }

    match run_direct_driver_install_as_admin(
        vjoy_exe.as_deref(),
        hidhide_exe.as_deref(),
        vjoy_id,
        whitelist_exe.as_deref(),
        |_| {},
    ) {
        Ok(()) => Some(0),
        Err(_) => Some(1),
    }
}

/// Stáhne a pod jedním čistým Win32 UAC potvrzením naší vlastní aplikace nainstaluje chybějící ovladače (NULOVÝ PowerShell!)
pub fn install_missing_drivers_blocking(
    need_vjoy: bool,
    need_hidhide: bool,
    vjoy_device_id: u32,
    state: Arc<Mutex<DriverInstallProgress>>,
) -> Result<bool, String> {
    let (vjoy_installer_path, hidhide_installer_path) =
        download_driver_installers(need_vjoy, need_hidhide, |msg, _| {
            set_step(&state, msg.to_string());
        })?;

    set_step(
        &state,
        "Potvrď prosím oprávnění správce pro DualSense FFB Studio (okno UAC)...",
    );

    let current_exe = std::env::current_exe().ok();
    elevate_self_for_driver_setup(
        vjoy_installer_path.as_deref(),
        hidhide_installer_path.as_deref(),
        vjoy_device_id.max(1),
        current_exe.as_deref(),
    )?;

    let vjoy_ok = is_vjoy_dll_present();
    let hidhide_ok = is_hidhide_cli_present();

    if need_vjoy && !vjoy_ok {
        return Err(
            "Instalace vJoy nebyla dokončena (zkontroluj, zda nebylo zamítnuto okno UAC)."
                .to_string(),
        );
    }

    let reboot_recommended = need_hidhide && hidhide_ok;
    let summary = match (vjoy_ok, hidhide_ok) {
        (true, true) => {
            if reboot_recommended {
                "Ovladače vJoy (#1, 6 os, 24 tlačítek) i HidHide jsou nainstalovány! Volant vJoy funguje ihned; pro plnou aktivaci HidHide doporučujeme jednou restartovat PC.".to_string()
            } else {
                "Ovladače vJoy i HidHide jsou připraveny a aktivní!".to_string()
            }
        }
        (true, false) => {
            "Virtuální volant vJoy #1 byl úspěšně nainstalován a nakonfigurován! (HidHide zatím chybí)".to_string()
        }
        _ => "Instalace ovladačů doběhla.".to_string(),
    };

    if let Ok(mut g) = state.lock() {
        *g = DriverInstallProgress::Completed {
            summary,
            reboot_recommended,
        };
    }

    Ok(reboot_recommended)
}

/// Samostatná automatická konfigurace vJoy Zařízení #1 přes čisté Win32 UAC (bez PowerShellu)
pub fn configure_vjoy_device_elevated(vjoy_device_id: u32) -> Result<(), String> {
    let current_exe = std::env::current_exe().ok();
    elevate_self_for_driver_setup(None, None, vjoy_device_id.max(1), current_exe.as_deref())
}

#[cfg(windows)]
fn quote_win_arg(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\\\""))
}

fn elevate_self_for_driver_setup(
    vjoy_exe: Option<&Path>,
    hidhide_exe: Option<&Path>,
    vjoy_id: u32,
    whitelist_exe: Option<&Path>,
) -> Result<(), String> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Threading::{
            GetExitCodeProcess, WaitForSingleObject, INFINITE,
        };
        use windows_sys::Win32::UI::Shell::{
            ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
        };
        use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;

        let self_exe = std::env::current_exe()
            .map_err(|e| format!("Nelze zjistit cestu k aplikaci: {e}"))?;

        let mut parts = vec![
            "--elevated-driver-setup".to_string(),
            "--vjoy-id".to_string(),
            vjoy_id.to_string(),
        ];
        if let Some(vj) = vjoy_exe {
            parts.push("--vjoy-exe".to_string());
            parts.push(quote_win_arg(&vj.to_string_lossy()));
        }
        if let Some(hh) = hidhide_exe {
            parts.push("--hidhide-exe".to_string());
            parts.push(quote_win_arg(&hh.to_string_lossy()));
        }
        if let Some(wl) = whitelist_exe {
            parts.push("--whitelist-exe".to_string());
            parts.push(quote_win_arg(&wl.to_string_lossy()));
        }

        let verb_w: Vec<u16> = "runas\0".encode_utf16().collect();
        let file_w: Vec<u16> = format!("{}\0", self_exe.display()).encode_utf16().collect();
        let params_w: Vec<u16> = format!("{}\0", parts.join(" ")).encode_utf16().collect();

        unsafe {
            let mut sei: SHELLEXECUTEINFOW = core::mem::zeroed();
            sei.cbSize = core::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
            sei.fMask = SEE_MASK_NOCLOSEPROCESS;
            sei.lpVerb = verb_w.as_ptr();
            sei.lpFile = file_w.as_ptr();
            sei.lpParameters = params_w.as_ptr();
            sei.nShow = SW_HIDE;

            if ShellExecuteExW(&mut sei) == 0 {
                return Err(
                    "Potvrzení správce (UAC) bylo zrušeno – instalace ovladačů nebyla provedena."
                        .to_string(),
                );
            }

            if !sei.hProcess.is_null() {
                WaitForSingleObject(sei.hProcess, INFINITE);
                let mut exit_code: u32 = 0;
                let _ = GetExitCodeProcess(sei.hProcess, &mut exit_code);
                let _ = CloseHandle(sei.hProcess);
                if exit_code != 0 && exit_code != 3010 {
                    return Err(format!(
                        "Instalace ovladačů skončila s návratovým kódem {exit_code}."
                    ));
                }
            }
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = (vjoy_exe, hidhide_exe, vjoy_id, whitelist_exe);
        Err("Automatická instalace Windows ovladačů běží pouze na Windows.".to_string())
    }
}

fn resolve_github_exe_asset(api_urls: &[&str]) -> Option<String> {
    for &api_url in api_urls {
        if let Ok(resp) = ureq::get(api_url)
            .set("User-Agent", "DualSenseFFBStudioV2-DriverInstaller")
            .set("Accept", "application/vnd.github+json")
            .call()
        {
            if let Ok(parsed) = resp.into_json::<GithubReleaseResp>() {
                if let Some(asset) = parsed
                    .assets
                    .iter()
                    .find(|a| a.name.to_ascii_lowercase().ends_with(".exe"))
                {
                    return Some(asset.browser_download_url.clone());
                }
            }
        }
    }
    None
}

fn download_file_streaming(
    url: &str,
    dest: &Path,
    mut on_chunk: impl FnMut(u64, Option<u64>),
) -> Result<(), String> {
    let resp = ureq::get(url)
        .set("User-Agent", "DualSenseFFBStudioV2-DriverInstaller")
        .call()
        .map_err(|e| e.to_string())?;

    let total_len = resp
        .header("Content-Length")
        .and_then(|s| s.parse::<u64>().ok());

    let mut reader = resp.into_reader();
    let mut f = File::create(dest).map_err(|e| e.to_string())?;

    let mut buf = [0u8; 32 * 1024];
    let mut downloaded: u64 = 0;
    let mut last_report: u64 = 0;

    loop {
        let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        f.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        downloaded += n as u64;
        if downloaded - last_report >= 96 * 1024 {
            last_report = downloaded;
            on_chunk(downloaded, total_len);
        }
    }
    on_chunk(downloaded, total_len);
    f.flush().map_err(|e| e.to_string())?;

    if downloaded < 50_000 {
        return Err("Stažený soubor je neúplný.".to_string());
    }
    Ok(())
}
