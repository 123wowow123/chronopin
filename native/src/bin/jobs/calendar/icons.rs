use super::*;
use image::ImageFormat;
use std::io::Cursor;
#[path = "../../../brand.rs"]
mod brand;

fn tile(size: u32, share: f64, dark: bool, badge: bool) -> Result<Vec<u8>> {
    let mut out = Cursor::new(vec![]);
    let icon = brand::mark(size, share, dark, badge)?;
    icon.write_to(&mut out, ImageFormat::Png)?;
    Ok(out.into_inner())
}
fn ico() -> Result<Vec<u8>> {
    let mut data = vec![0u8; 6 + 3 * 16];
    data[2] = 1;
    data[4] = 3;
    for (i, size) in [16u32, 32, 48].into_iter().enumerate() {
        let png = tile(size, 1., false, false)?;
        let entry = 6 + 16 * i;
        let offset = data.len() as u32;
        data[entry..entry + 8].copy_from_slice(&[size as u8, size as u8, 0, 0, 1, 0, 32, 0]);
        data[entry + 8..entry + 12].copy_from_slice(&(png.len() as u32).to_le_bytes());
        data[entry + 12..entry + 16].copy_from_slice(&offset.to_le_bytes());
        data.extend(png);
    }
    Ok(data)
}
pub(super) fn build(root: &Path, args: &[String]) -> Result<()> {
    let flags = parse(args, &["dry-run"], &["out"])?;
    let out = flags
        .get("out")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("public"));
    let write = |name: &str, bytes: Vec<u8>| -> Result<()> {
        println!("{name}: {} bytes", bytes.len());
        if !flags.contains_key("dry-run") {
            save(&out.join(name), &bytes)?
        }
        Ok(())
    };
    write("favicon.ico", ico()?)?;
    for (name, size, share, dark, badge) in [
        ("apple-touch-icon.png", 180, 128. / 180., true, false),
        ("icons/icon-192.png", 192, 0.72, true, false),
        ("icons/icon-512.png", 512, 0.72, true, false),
        ("icons/icon-maskable-512.png", 512, 0.5, true, false),
        ("icons/badge-96.png", 96, 0.9, false, true),
        ("icons/email-logo.png", 96, 1., false, false),
    ] {
        write(name, tile(size, share, dark, badge)?)?;
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn multi_size_icon() {
        let bytes = ico().unwrap();
        assert_eq!(&bytes[..6], &[0, 0, 1, 0, 3, 0]);
        for i in 0..3 {
            let entry = 6 + 16 * i;
            let offset =
                u32::from_le_bytes(bytes[entry + 12..entry + 16].try_into().unwrap()) as usize;
            let image = image::load_from_memory(&bytes[offset..])
                .unwrap()
                .into_rgba8();
            assert_eq!(image.width(), bytes[entry] as u32);
            assert!(image.pixels().any(|p| p[3] == 255));
            assert_eq!(image.get_pixel(0, 0)[3], 0);
        }
    }
}
