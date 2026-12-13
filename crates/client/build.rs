// Вшивает иконку и сведения о версии в .exe под Windows.
fn main() {
    println!("cargo:rerun-if-changed=../../assets/icon/buildastrat.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../assets/icon/buildastrat.ico");
        res.set("ProductName", "BuildAStrat");
        res.set("FileDescription", "BuildAStrat");
        if let Err(e) = res.compile() {
            println!("cargo:warning=иконка exe не вшита: {e}");
        }
    }
}
