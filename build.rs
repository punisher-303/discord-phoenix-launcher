#[cfg(target_os = "windows")]
fn main() {
    // Embed the application icon into the Windows executable so Explorer, the
    // taskbar and Task Manager all show the app logo (same as the runtime
    // window icon). embed-resource compiles the .rc file with rc.exe when it
    // is available (CI runners and machines with the Windows SDK); on machines
    // without rc.exe the call fails and is ignored, so the build still
    // succeeds and the runtime window icon is used instead.
    let _ = embed_resource::compile("assets/icon.rc", embed_resource::NONE);
    println!("cargo:rerun-if-changed=assets/icon.rc");
    println!("cargo:rerun-if-changed=assets/icon.ico");
}

#[cfg(not(target_os = "windows"))]
fn main() {}