//! Embeds `assets/hirari.ico` and Windows version metadata into `hirari.exe`.

fn main() {
    println!("cargo:rerun-if-changed=assets/hirari.ico");
    #[cfg(target_os = "windows")]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon_with_id("assets/hirari.ico", "1");
        res.set("ProductName", "Hirari—ひらり");
        res.set("FileDescription", "Lightweight Japanese-Immersion Web Browser");
        res.compile().expect("failed to compile Windows icon resource");
    }
}
