//! The one image a turn may carry: the selected file, when it is a raster image the
//! endpoint can size, and small enough not to waste the context.

use std::path::Path;

use rf_ai::Part;

/// 2 MB of a photo is plenty for the model; bigger files are described by their facts.
const MAX_IMAGE_BYTES: u64 = 2 * 1024 * 1024;

pub fn attach(path: &Path) -> Option<Part> {
    let facts = rf_agent::facts::facts(path).ok()?;
    if !facts.viewable_image || facts.size == 0 || facts.size > MAX_IMAGE_BYTES {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    Some(Part::image(facts.mime, rf_ai::base64::encode(&bytes)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_small_png_is_attached_and_a_text_file_is_not() {
        let dir = std::env::temp_dir().join(format!("fw-vision-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let png = dir.join("x.png");
        std::fs::write(&png, [0x89, b'P', b'N', b'G', 0, 0, 0, 0]).unwrap();
        assert!(matches!(attach(&png), Some(Part::Image { .. })));
        let txt = dir.join("x.txt");
        std::fs::write(&txt, b"hello").unwrap();
        assert!(attach(&txt).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
