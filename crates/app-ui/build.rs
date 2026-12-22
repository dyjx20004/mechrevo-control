use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=assets/app.ico");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let icon_path = manifest_dir
        .join("assets")
        .join("app.ico")
        .to_string_lossy()
        .replace('\\', "/");
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.1.0".to_string());
    let mut parts: Vec<String> = version
        .split('.')
        .take(4)
        .map(|s| s.parse::<u32>().unwrap_or(0).to_string())
        .collect();
    while parts.len() < 4 {
        parts.push("0".to_string());
    }
    let file_version = parts.join(",");

    let rc_template = std::fs::read_to_string(manifest_dir.join("app.rc"))
        .expect("failed to read app.rc template");
    let rendered = rc_template
        .replace("@ICON@", &icon_path)
        .replace("@FILEVERSION@", &file_version)
        .replace("@VERSION@", &version);

    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let out_rc = out_dir.join("app.rc");
    std::fs::write(&out_rc, rendered).expect("failed to write generated app.rc");

    embed_resource::compile(&out_rc, embed_resource::NONE)
        .manifest_optional()
        .unwrap_or_else(|err| panic!("cannot compile Windows resource app.rc: {err}"));
}
