fn main() {
    // The Common Controls v6 manifest is embedded below for every target
    // instead of by tauri-build (bins only): `cargo test` binaries without it
    // fail to start on Windows with STATUS_ENTRYPOINT_NOT_FOUND (0xC0000139).
    let windows = tauri_build::WindowsAttributes::new_without_app_manifest();
    tauri_build::try_build(tauri_build::Attributes::new().windows_attributes(windows))
        .expect("tauri build script failed");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=windows/app-manifest.rc");
        println!("cargo:rerun-if-changed=windows/app.manifest");
        embed_resource::compile_for_everything("windows/app-manifest.rc", embed_resource::NONE)
            .manifest_required()
            .unwrap();
    }
}
