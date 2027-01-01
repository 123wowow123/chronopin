use super::*;

// HEIF still images only. Sequences and video share this container format.
pub(super) fn is_still(data: &[u8]) -> bool {
    matches!(
        data.get(4..12),
        Some(b"ftypheic" | b"ftypheix" | b"ftypmif1")
    )
}

pub(super) fn decode(bytes: &[u8]) -> Result<DynamicImage> {
    // Keep the permit on the blocking thread, even if the client disconnects.
    static DECODERS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
    let _permit = DECODERS.try_acquire().map_err(|_| OFF)?;
    if bytes.len() > 15 * MB {
        return Err(LARGE);
    }
    let info = heic_rs::probe(bytes).map_err(|_| BAD)?;
    check_dimensions(info.width, info.height)?;
    check_dimensions(info.coded_width, info.coded_height)?;

    // A tiled iPhone photo retains the decoded tiles until compositing. Count
    // the coded images as well as the (potentially much smaller) display crop.
    let ctx = heic_rs::context::Context::open(bytes).map_err(|_| BAD)?;
    let id = ctx.meta.primary;
    let items = ctx
        .grid(id)
        .map_err(|_| BAD)?
        .map_or_else(|| vec![id], |(_, tiles)| tiles);
    if items.len() > 256 {
        return Err(LARGE);
    }
    let mut total = 0;
    for item in items {
        let config = ctx.props(item).map_err(|_| BAD)?.hvcc.ok_or(BAD)?;
        let tile = heic_rs::hevc::probe(&config.parameter_sets()).map_err(|_| BAD)?;
        check_dimensions(tile.width, tile.height)?;
        total += u64::from(tile.width) * u64::from(tile.height);
        if total > MAX_PIXELS {
            return Err(LARGE);
        }
    }

    // Apply the container crop/rotation/mirror once. The EXIF orientation
    // may describe the very same rotation, so do not apply it a second time.
    let options = heic_rs::DecodeOptions {
        max_pixels: Some(MAX_PIXELS),
        ..Default::default()
    };
    let rgb = heic_rs::decode(bytes, &options).map_err(|_| BAD)?;
    image::RgbImage::from_raw(rgb.width, rgb.height, rgb.data)
        .map(DynamicImage::ImageRgb8)
        .ok_or(BAD)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiled_heic_keeps_the_last_column_and_crops_padding() {
        // Only the first column of the second 512-pixel tile is visible.
        let mut photo =
            heic_rs::Image::zeroed(513, 32, heic_rs::PixelLayout::Rgb8, MAX_PIXELS).unwrap();
        for row in photo.data.as_chunks_mut::<{ 513 * 3 }>().0 {
            row[512 * 3..].copy_from_slice(&[255, 64, 32]);
        }
        let bytes = heic_rs::encode(&photo, &heic_rs::EncodeOptions::lossless()).unwrap();
        let grid = heic_rs::probe(&bytes).unwrap().grid.unwrap();
        assert_eq!((grid.columns, grid.rows), (2, 1));

        let decoded = decode(&bytes).unwrap().into_rgb8();
        assert_eq!(decoded.dimensions(), (513, 32));
        assert_eq!(decoded.get_pixel(511, 31).0, [0, 0, 0]);
        assert_eq!(decoded.get_pixel(512, 31).0, [255, 64, 32]);
    }

    #[test]
    fn heic_upload_normalizes_stills_and_rejects_other_containers() {
        let photo = heic_rs::Image::zeroed(64, 32, heic_rs::PixelLayout::Rgb8, MAX_PIXELS).unwrap();
        let bytes = heic_rs::encode(&photo, &heic_rs::EncodeOptions::lossless()).unwrap();
        assert!(is_still(&bytes));
        assert!(photo_mime("application/octet-stream", &bytes));
        assert!(photo_mime("", &bytes));
        assert!(!photo_mime("video/mp4", &bytes));
        assert!(!photo_mime("application/octet-stream", b"not a photo"));
        assert!(!is_still(b"0000ftypavif"));
        assert!(!is_still(b"0000ftyphevc"));
        assert_eq!(decode(&bytes[..16]).err(), Some(BAD));
        let media = image_data(bytes, "message").unwrap();
        assert_eq!((media.w, media.h, media.mime), (64, 32, "image/jpeg"));
        assert_eq!(
            image::load_from_memory(&media.bytes).unwrap().dimensions(),
            (64, 32)
        );
    }
}
