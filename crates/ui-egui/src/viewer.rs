//! The picture the other screen shows while this one is the editor.

use std::sync::Arc;

use crate::PhotocraftApp;

/// A reduced picture of the open document, cached until the document changes.
pub struct ViewerCache {
    key: Option<(u64, u64)>,
    name: String,
    width: u32,
    height: u32,
    rgba: Arc<Vec<u8>>,
}

impl Default for ViewerCache {
    fn default() -> Self {
        Self { key: None, name: String::new(), width: 0, height: 0, rgba: Arc::new(Vec::new()) }
    }
}

impl PhotocraftApp {
    /// The open document's picture, no wider or taller than 960 px. `None` on Home.
    pub fn viewer_picture(&self, cache: &mut ViewerCache) -> Option<(String, u32, u32, Arc<Vec<u8>>)> {
        let state = self.session.active()?;
        let doc = &state.doc;
        let key = (doc.id.0, state.revision);
        if cache.key != Some(key) {
            let (width, height) = fit(doc.size.width, doc.size.height, 960);
            let buffer = photocraft_compose::render_reduced(doc, width, height);
            let mut rgba = Vec::with_capacity(buffer.px.len().saturating_mul(4));
            for px in &buffer.px {
                for channel in px {
                    let v = if channel.is_finite() { channel.clamp(0.0, 1.0) } else { 0.0 };
                    rgba.push((v * 255.0).round() as u8);
                }
            }
            cache.key = Some(key);
            cache.name = doc.name.clone();
            cache.width = width;
            cache.height = height;
            cache.rgba = Arc::new(rgba);
        }
        Some((cache.name.clone(), cache.width, cache.height, cache.rgba.clone()))
    }
}

fn fit(width: u32, height: u32, max_side: u32) -> (u32, u32) {
    let width = width.max(1);
    let height = height.max(1);
    let long = width.max(height);
    if long <= max_side {
        return (width, height);
    }
    let scale = max_side as f32 / long as f32;
    (((width as f32 * scale).round() as u32).max(1), ((height as f32 * scale).round() as u32).max(1))
}
