fn main() {
    // Generate build-time information - just set a placeholder if vergen fails
    println!("cargo:rustc-env=VERGEN_GIT_SHA=unknown");

    #[cfg(windows)]
    {
        let mut res = winres::WindowsResource::new();
        res.set_icon("assets/icon.ico");
        if let Err(e) = res.compile() {
            eprintln!("Failed to compile Windows resources: {}", e);
        }
    }
}
