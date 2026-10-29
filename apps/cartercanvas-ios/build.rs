//! Embeds the carterware brand faces from a carterware-fonts checkout (`CARTERWARE_FONTS_DIR`, an
//! absolute path; `tools/fetch-brand-fonts.sh` fills one), checking each file against its pin in
//! `brand-fonts.txt`. Without it the app draws its interface in the engine's bundled faces, so it
//! still builds, tests and runs; `CARTERWARE_FONTS_REQUIRED=1` (release builds) makes that an error.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

const ROLES: [&str; 5] = ["regular", "medium", "semibold", "mono", "display"];

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=brand-fonts.txt");
    println!("cargo::rerun-if-env-changed=CARTERWARE_FONTS_DIR");
    println!("cargo::rerun-if-env-changed=CARTERWARE_FONTS_REQUIRED");
    let required = std::env::var_os("CARTERWARE_FONTS_REQUIRED").is_some_and(|v| v == "1");
    let faces = match std::env::var_os("CARTERWARE_FONTS_DIR").filter(|d| !d.is_empty()) {
        Some(dir) => match faces(Path::new(&dir)) {
            Ok(f) => Some(f),
            Err(e) if required => {
                println!("cargo::error=CARTERWARE_FONTS_DIR={}: {e}", Path::new(&dir).display());
                None
            }
            Err(e) => {
                println!("cargo::warning=building without the carterware brand faces: CARTERWARE_FONTS_DIR={}: {e}", Path::new(&dir).display());
                None
            }
        },
        None if required => {
            println!(
                "cargo::error=CARTERWARE_FONTS_REQUIRED=1 but CARTERWARE_FONTS_DIR is unset: run tools/fetch-brand-fonts.sh (in this app's folder) and point it at the folder (absolute path)"
            );
            None
        }
        None => None,
    };
    let Some(out) = std::env::var_os("OUT_DIR").map(PathBuf::from) else {
        println!("cargo::error=OUT_DIR is unset");
        return;
    };
    let out = out.join("brand_faces.rs");
    if let Err(e) = std::fs::write(&out, source(faces.as_deref())) {
        println!("cargo::error=writing {}: {e}", out.display());
    }
}

/// The embedded faces' paths in [`ROLES`] order, each verified against its pin.
fn faces(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let pins = std::fs::read_to_string("brand-fonts.txt").map_err(|e| format!("reading brand-fonts.txt: {e}"))?;
    let mut found: Vec<Option<PathBuf>> = vec![None; ROLES.len()];
    for line in pins.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let fields: Vec<&str> = line.split('|').map(str::trim).collect();
        let [role, file, hash, _source] = fields[..] else {
            return Err(format!("brand-fonts.txt: expected 4 fields in “{line}”"));
        };
        let Some(slot) = ROLES.iter().position(|r| *r == role) else { continue };
        let path = dir.join(file);
        println!("cargo::rerun-if-changed={}", path.display());
        let bytes = std::fs::read(&path).map_err(|e| format!("{file}: {e} (run tools/fetch-brand-fonts.sh)"))?;
        let got: String = Sha256::digest(&bytes).iter().fold(String::new(), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        });
        if got != hash {
            return Err(format!("{file} has sha256 {got}, expected {hash} (run tools/fetch-brand-fonts.sh)"));
        }
        if let Some(s) = found.get_mut(slot) {
            *s = Some(path);
        }
    }
    found.into_iter().zip(ROLES).map(|(p, role)| p.ok_or_else(|| format!("brand-fonts.txt pins no {role} face"))).collect()
}

fn source(faces: Option<&[PathBuf]>) -> String {
    let Some([regular, medium, semibold, mono, display]) = faces else {
        return "/// Built without CARTERWARE_FONTS_DIR: the engine's bundled faces draw the interface.\npub const BRAND_FACES: Option<UiFaces> = None;\n"
            .into();
    };
    let lit = |p: &PathBuf| format!("include_bytes!({:?})", p.display().to_string());
    format!(
        "/// The carterware brand faces, embedded from CARTERWARE_FONTS_DIR.\npub const BRAND_FACES: Option<UiFaces> = Some(UiFaces {{\n    regular: {},\n    medium: {},\n    semibold: {},\n    mono: {},\n    display: Some({}),\n}});\n",
        lit(regular),
        lit(medium),
        lit(semibold),
        lit(mono),
        lit(display)
    )
}
