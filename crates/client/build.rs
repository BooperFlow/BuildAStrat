// 1. Вшивает иконку и сведения о версии в .exe под Windows.
// 2. Linux: звуку нужна libasound. Если dev-пакет (libasound2-dev) не стоит,
//    но сама библиотека libasound.so.2 есть — делаем ссылку для линкера.
fn main() {
    println!("cargo:rerun-if-changed=../../assets/icon/buildastrat.ico");
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if os == "windows" {
        // ресурс с иконкой собираем windres (MinGW) без лишних зависимостей
        let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
        let ico = std::fs::canonicalize("../../assets/icon/buildastrat.ico").unwrap();
        let rc = out.join("app.rc");
        let ver = std::env::var("CARGO_PKG_VERSION").unwrap();
        let nums: Vec<&str> = ver.split('.').collect();
        let v4 = format!("{},{},{},0", nums.first().unwrap_or(&"0"), nums.get(1).unwrap_or(&"0"), nums.get(2).unwrap_or(&"0"));
        std::fs::write(
            &rc,
            format!(
                "1 ICON \"{}\"\n1 VERSIONINFO FILEVERSION {v4} PRODUCTVERSION {v4}\nBEGIN BLOCK \"StringFileInfo\" BEGIN BLOCK \"040904b0\" BEGIN VALUE \"ProductName\", \"BuildAStrat\" VALUE \"FileDescription\", \"BuildAStrat\" VALUE \"ProductVersion\", \"{ver}\" END END BLOCK \"VarFileInfo\" BEGIN VALUE \"Translation\", 0x409, 1200 END END\n",
                ico.display().to_string().replace('\\', "/")
            ),
        )
        .unwrap();
        let obj = out.join("app.res.o");
        let windres = std::env::var("WINDRES").unwrap_or_else(|_| "x86_64-w64-mingw32-windres".into());
        match std::process::Command::new(&windres).arg(&rc).arg("-O").arg("coff").arg("-o").arg(&obj).status() {
            Ok(s) if s.success() => println!("cargo:rustc-link-arg-bins={}", obj.display()),
            _ => println!("cargo:warning=иконка exe не вшита (нет {windres})"),
        }
    }
    if os == "linux" && std::env::var("HOST") == std::env::var("TARGET") {
        let dirs = ["/usr/lib/x86_64-linux-gnu", "/usr/lib64", "/usr/lib", "/lib/x86_64-linux-gnu"];
        let has_dev = dirs.iter().any(|d| std::path::Path::new(d).join("libasound.so").exists());
        if !has_dev {
            if let Some(lib) = dirs.iter().map(|d| std::path::Path::new(d).join("libasound.so.2")).find(|p| p.exists()) {
                let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("alsa");
                let _ = std::fs::create_dir_all(&out);
                let link = out.join("libasound.so");
                let _ = std::fs::remove_file(&link);
                #[cfg(unix)]
                if std::os::unix::fs::symlink(&lib, &link).is_ok() {
                    println!("cargo:rustc-link-search=native={}", out.display());
                }
            }
        }
    }
}
