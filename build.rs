use flate2::write::ZlibEncoder;
use flate2::Compression;
use std::env;
use std::fs::{self, File};
use std::io::Write;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-env-changed=DUALSENSE_EMBED_EXE");
    println!("cargo:rerun-if-changed=assets/app_icon.ico");
    println!("cargo:rerun-if-changed=assets/app.manifest");
    println!("cargo:rerun-if-changed=assets/setup.manifest");
    println!("cargo:rerun-if-changed=assets/app.rc");
    println!("cargo:rerun-if-changed=assets/setup.rc");

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    let payload_path = out_dir.join("app_payload.zlib");

    let raw_bytes = if let Ok(exe_path) = env::var("DUALSENSE_EMBED_EXE") {
        println!("cargo:rerun-if-changed={exe_path}");
        fs::read(&exe_path).unwrap_or_default()
    } else {
        Vec::new()
    };

    let out_file = File::create(&payload_path).expect("Nelze vytvořit app_payload.zlib");
    let mut encoder = ZlibEncoder::new(out_file, Compression::best());
    encoder
        .write_all(&raw_bytes)
        .expect("Chyba komprese payloadu");
    encoder.finish().expect("Chyba dokončení zlib komprese");

    // Kompilace Win32 ikon a manifestů pomocí windres při cílení na Windows
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let windres_candidates = ["x86_64-w64-mingw32-windres", "windres"];
        let windres = windres_candidates.into_iter().find(|cmd| {
            Command::new(cmd)
                .arg("--version")
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false)
        });

        if let Some(wr) = windres {
            let app_obj = out_dir.join("app_res.o");
            let setup_obj = out_dir.join("setup_res.o");

            if Command::new(wr)
                .args(["assets/app.rc", "-O", "coff", "-o"])
                .arg(&app_obj)
                .status()
                .map(|s| s.success())
                .unwrap_or(false)
            {
                println!(
                    "cargo:rustc-link-arg-bin=dualsense-ffb-studio={}",
                    app_obj.display()
                );
            }

            if Command::new(wr)
                .args(["assets/setup.rc", "-O", "coff", "-o"])
                .arg(&setup_obj)
                .status()
                .map(|s| s.success())
                .unwrap_or(false)
            {
                println!(
                    "cargo:rustc-link-arg-bin=dualsense-ffb-setup={}",
                    setup_obj.display()
                );
            }
        }
    }
}
