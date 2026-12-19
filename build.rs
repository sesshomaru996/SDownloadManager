fn main() {
    println!("cargo:rerun-if-changed=extension");
    let mut files = String::from("&[\n");
    for entry in std::fs::read_dir("extension").unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap();
        if name.starts_with("README") || name.ends_with(".test.cjs") || !path.is_file() {
            continue;
        }
        let source = std::env::current_dir().unwrap().join(&path);
        files.push_str(&format!("({name:?}, include_bytes!({source:?}) as &[u8]),\n"));
    }
    files.push(']');
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    std::fs::write(out.join("extension.rs"), files).unwrap();
    tauri_build::build()
}
