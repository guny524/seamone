use sha2::{Digest, Sha256};
use std::{
    env,
    error::Error,
    fs,
    io::Read,
    path::{Path, PathBuf},
};

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo:rustc-check-cfg=cfg(bundled_silero)");
    println!("cargo:rerun-if-env-changed=SEAMONE_BUNDLE_SILERO");
    if let Some(path) = env::var_os("SEAMONE_BUNDLE_SILERO") {
        println!("cargo:rerun-if-changed={}", Path::new(&path).display());
        let mut bytes = Vec::new();
        fs::File::open(path)?
            .take(2_327_525)
            .read_to_end(&mut bytes)?;
        if format!("{:x}", Sha256::digest(&bytes)) != include_str!("silero-v5.1.2.sha256").trim() {
            return Err("expected the official Silero v5.1.2 model".into());
        }
        fs::write(
            PathBuf::from(env::var_os("OUT_DIR").ok_or("missing OUT_DIR")?).join("silero_vad.onnx"),
            bytes,
        )?;
        println!("cargo:rustc-cfg=bundled_silero");
    }
    Ok(())
}
