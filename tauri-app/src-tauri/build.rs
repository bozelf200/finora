fn main() {
    #[cfg(target_os = "macos")]
    {
        use std::env;
        use std::path::PathBuf;
        use std::process::Command;

        println!("cargo:rerun-if-changed=macos/touchid.m");
        let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
        if target_os == "macos" {
            let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
            let obj = out_dir.join("touchid.o");
            let lib = out_dir.join("libfinora_touchid.a");
            let status = Command::new("xcrun")
                .args(["clang", "-fobjc-arc", "-c", "macos/touchid.m", "-o"])
                .arg(&obj)
                .status()
                .expect("failed running xcrun clang for touchid.m");
            assert!(status.success(), "clang failed compiling macos/touchid.m");

            let ar_status = Command::new("ar")
                .args(["rcs"])
                .arg(&lib)
                .arg(&obj)
                .status()
                .expect("failed running ar");
            assert!(ar_status.success(), "ar failed creating libfinora_touchid.a");

            println!("cargo:rustc-link-search=native={}", out_dir.display());
            println!("cargo:rustc-link-lib=static=finora_touchid");
            println!("cargo:rustc-link-lib=framework=LocalAuthentication");
            println!("cargo:rustc-link-lib=framework=Security");
            println!("cargo:rustc-link-lib=framework=Foundation");
        }
    }
    tauri_build::try_build(
        tauri_build::Attributes::new().app_manifest(
            tauri_build::AppManifest::new().commands(&[
                "discover_lan_servers",
                "touchid_status",
                "touchid_save",
                "touchid_unlock",
                "touchid_delete",
                "open_external_url",
                "open_bank_auth_window",
                "mobile_sync_summary",
                "mobile_list_txs",
                "mobile_create_tx",
                "mobile_update_tx",
                "mobile_delete_tx",
                "mobile_pending_outbox",
                "mobile_mark_synced",
                "mobile_apply_pull",
                "mobile_set_cursor",
                "mobile_verify_cert_pin",
                "mobile_list_accounts",
                "mobile_create_account",
                "mobile_delete_account",
                "mobile_list_categories",
                "mobile_list_conflicts",
                "mobile_resolve_conflict",
                "mobile_dashboard",
                "mobile_get_config",
                "mobile_set_config",
                "mobile_http_request",
                "mobile_probe_lan",
                "mobile_upsert_accounts",
                "mobile_upsert_categories",
                "mobile_sync_splits",
            ]),
        ),
    )
    .expect("failed to run tauri-build");
}
