//! Gives the Windows program its icon (Explorer, shortcuts, taskbar). Does nothing on other systems.

fn main() {
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=assets/lanshare.rc");
        println!("cargo:rerun-if-changed=assets/lanshare.ico");
        if let Err(e) = embed_resource::compile("assets/lanshare.rc", embed_resource::NONE).manifest_optional() {
            println!("cargo:warning=no icon in the exe: {e}");
        }
    }
    println!("cargo:rerun-if-changed=build.rs");
}
