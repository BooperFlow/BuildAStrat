// 1. Вшивает иконку и сведения о версии в .exe под Windows.
// 2. Linux: звуку нужна libasound. Если dev-пакет (libasound2-dev) не стоит,
//    но сама библиотека libasound.so.2 есть — делаем ссылку для линкера.
fn main() {
    println!("cargo:rerun-if-changed=../../assets/icon/buildastrat.ico");
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if os == "windows" {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../assets/icon/buildastrat.ico");
        res.set("ProductName", "BuildAStrat");
        res.set("FileDescription", "BuildAStrat");
        if let Err(e) = res.compile() {
            println!("cargo:warning=иконка exe не вшита: {e}");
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
