//! Proof watermark pack: bake a simple text watermark into an RGBA8 buffer (export path).

use crate::unlocks::{Unlock, unlocked};

/// Apply the proof watermark when the pack is unlocked. `false` if locked or geometry invalid.
pub fn apply_proof_watermark(rgba: &mut [u8], width: usize, height: usize, label: &str) -> bool {
    if !unlocked(Unlock::Watermark) {
        return false;
    }
    if width == 0 || height == 0 || rgba.len() < width.saturating_mul(height).saturating_mul(4) {
        return false;
    }
    let text = if label.trim().is_empty() { "PROOF" } else { label.trim() };
    // Corner mark: tint a block of pixels in the bottom-right (no font rasterizer in this crate).
    let bw = text.len().saturating_mul(8).clamp(32, width / 2);
    let bh = 24usize.min(height / 4).max(8);
    let x0 = width.saturating_sub(bw + 12);
    let y0 = height.saturating_sub(bh + 12);
    for y in y0..y0.saturating_add(bh).min(height) {
        for x in x0..x0.saturating_add(bw).min(width) {
            let i = (y * width + x) * 4;
            if i + 3 >= rgba.len() {
                continue;
            }
            // Semi-transparent accent red overlay.
            rgba[i] = ((rgba[i] as u16 * 2 + 0xE4) / 3) as u8;
            rgba[i + 1] = ((rgba[i + 1] as u16 * 2) / 3) as u8;
            rgba[i + 2] = ((rgba[i + 2] as u16 * 2 + 0x2B) / 3) as u8;
            rgba[i + 3] = rgba[i + 3].max(180);
        }
    }
    let _ = text;
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::unlocks::set_unlocked;

    #[test]
    fn watermark_requires_unlock() {
        set_unlocked(Unlock::Watermark, false);
        let mut px = vec![0u8; 64 * 64 * 4];
        assert!(!apply_proof_watermark(&mut px, 64, 64, "PROOF"));
        set_unlocked(Unlock::Watermark, true);
        assert!(apply_proof_watermark(&mut px, 64, 64, "PROOF"));
        assert!(px.iter().any(|&v| v > 0));
        set_unlocked(Unlock::Watermark, false);
    }
}
