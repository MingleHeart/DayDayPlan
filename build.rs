#[cfg(all(windows, feature = "desktop"))]
fn main() {
    use resvg::{tiny_skia, usvg};
    use std::{env, fs, path::PathBuf};

    println!("cargo:rerun-if-changed=assets/dayplan.svg");
    println!("cargo:rerun-if-changed=assets/dayplan.rc");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let tree = usvg::Tree::from_data(include_bytes!("assets/dayplan.svg"), &Default::default())
        .expect("invalid Dayplan SVG");

    // ICO directory followed by one transparent PNG per Windows display size.
    const SIZES: [u32; 8] = [16, 20, 24, 32, 40, 48, 64, 256];
    let mut ico = vec![0, 0, 1, 0, SIZES.len() as u8, 0];
    ico.resize(6 + 16 * SIZES.len(), 0);
    for (index, side) in SIZES.into_iter().enumerate() {
        let mut image = tiny_skia::Pixmap::new(side, side).unwrap();
        let scale = side as f32 / tree.size().width();
        resvg::render(
            &tree,
            tiny_skia::Transform::from_scale(scale, scale),
            &mut image.as_mut(),
        );
        let png = image.encode_png().unwrap();
        let offset = ico.len() as u32;
        let entry = &mut ico[6 + index * 16..][..16];
        // In an ICO entry a dimension of zero denotes 256 pixels.
        entry[..8].copy_from_slice(&[side as u8, side as u8, 0, 0, 1, 0, 32, 0]);
        entry[8..12].copy_from_slice(&(png.len() as u32).to_le_bytes());
        entry[12..].copy_from_slice(&offset.to_le_bytes());
        ico.extend_from_slice(&png);
    }

    fs::write(out.join("dayplan.ico"), ico).unwrap();
    // Keep Windows Explorer and the app in sync with the Cargo package.
    fs::write(
        out.join("dayplan-version.h"),
        format!(
            "#define DAYPLAN_VERSION {},{},{},0\n#define DAYPLAN_VERSION_STR \"{}\"\n",
            env!("CARGO_PKG_VERSION_MAJOR"),
            env!("CARGO_PKG_VERSION_MINOR"),
            env!("CARGO_PKG_VERSION_PATCH"),
            env!("CARGO_PKG_VERSION"),
        ),
    )
    .unwrap();
    embed_resource::compile_for(
        "assets/dayplan.rc",
        ["dayplan", "dayplan-mcp"],
        embed_resource::ParamsIncludeDirs([out]),
    )
    .manifest_required()
    .expect("failed to embed Dayplan icon with the Windows SDK resource compiler");
}

#[cfg(not(all(windows, feature = "desktop")))]
fn main() {}
