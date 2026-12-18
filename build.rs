// Embeds icon.ico into the .exe (what you see in Explorer / Task Manager).
// If the icon can't be embedded for any reason, the build still succeeds without it.
fn main() {
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("icon.ico");
        if let Err(e) = res.compile() {
            println!("cargo:warning=icon not embedded: {e}");
        }
    }
}
