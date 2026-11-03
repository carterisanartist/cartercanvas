//! Layers moved by whole pixels (a Move tool drag): the next render shifts the pages it already
//! holds for them with GPU texture copies instead of converting and uploading every tile again.
//!
//! A move rebuilds every tile of a layer (each new tile straddles two old ones), so tile identity
//! alone would upload the whole layer on every drag frame: a full-canvas 12 MP layer re-uploaded
//! about 190 tiles a frame. With a hint only the tiles the copies can't fill (the edge the layer
//! uncovers, pixels brought in from beyond the canvas) are uploaded.

use super::textures::{ResKey, Resident, Stats};
use super::{Arc, Compositor, DocId, LayerId, Role, Surface, TileCoord};

/// One surface of `layer` that the next render shows moved: `to` holds the pixels of `from`
/// shifted by (`dx`, `dy`) whole pixels (`Surface::translated`), and `from` is what the previous
/// render showed. The compositor checks both against what it holds, so a hint that doesn't apply
/// (another render came between, the layer was edited) is ignored; the caller's promise is only
/// that `to` really is `from` moved.
#[derive(Clone)]
pub struct MoveHint {
    pub layer: LayerId,
    pub from: Surface,
    pub to: Surface,
    pub dx: i32,
    pub dy: i32,
}

/// A hint taken up by the render under way, with the pages that held `from` (they leave the
/// resident set: every page of the layer is replaced by a shifted copy).
pub(crate) struct Moving {
    hint: MoveHint,
    olds: Vec<(Role, Resident)>,
}

/// `a` and `b` are the same tile (or both absent).
fn same(a: Option<&Arc<photocraft_raster::Tile>>, b: Option<&Arc<photocraft_raster::Tile>>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        (None, None) => true,
        _ => false,
    }
}

/// The page's texels are `s` over its whole region: it holds exactly the tiles `s` has there.
fn holds(r: &Resident, s: &Surface) -> bool {
    r.region.tiles().all(|c| same(r.tiles.get(&c), s.tile(c)))
}

impl Compositor {
    /// The next render shows these surfaces moved ([`MoveHint`]). Replaces earlier hints that no
    /// render took up yet.
    pub fn hint_moved(&mut self, hints: Vec<MoveHint>) {
        self.moves = hints;
    }

    /// Start of a render of `doc`: take up the pending hints, moving the pages that hold their
    /// `from` surfaces out of the resident set.
    pub(crate) fn take_moves(&mut self, doc: DocId) {
        self.moving.clear();
        for hint in std::mem::take(&mut self.moves) {
            if hint.dx == 0 && hint.dy == 0 {
                continue;
            }
            let keys: Vec<ResKey> = self.residents.iter().filter(|(k, r)| k.0 == hint.layer && r.doc == doc && holds(r, &hint.from)).map(|(k, _)| *k).collect();
            let olds: Vec<(Role, Resident)> = keys.into_iter().filter_map(|k| Some((k.1, self.residents.remove(&k)?))).collect();
            if !olds.is_empty() {
                self.moving.push(Moving { hint, olds });
            }
        }
    }

    /// A new page `r` for `key` showing `surface`: when a hint says `surface` is a moved one whose
    /// old pages this render holds, copy their texels across shifted and mark the tiles the copies
    /// fill completely as current. Returns those tiles (the caller uploads only the others).
    pub(crate) fn shift_in(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        key: ResKey,
        surface: &Surface,
        r: &mut Resident,
        stats: &mut Stats,
    ) -> Vec<TileCoord> {
        let region = r.region;
        let Some(m) = self.moving.iter().find(|m| m.hint.layer == key.0 && region.tiles().all(|c| same(surface.tile(c), m.hint.to.tile(c)))) else {
            return Vec::new();
        };
        let (dx, dy) = (m.hint.dx, m.hint.dy);
        let mut filled = Vec::new();
        for (role, old) in &m.olds {
            let compatible = *role == key.1 && old.kind == r.kind && old.format == r.format && old.cmyk == r.cmyk && old.default_bits == r.default_bits;
            let k = old.region.translate(dx, dy).intersect(&region);
            if !compatible || k.is_empty() {
                continue;
            }
            let (Some(sx), Some(sy)) =
                (k.x0.checked_sub(dx).and_then(|x| x.checked_sub(old.region.x0)), k.y0.checked_sub(dy).and_then(|y| y.checked_sub(old.region.y0)))
            else {
                continue;
            };
            let (Ok(sx), Ok(sy), Ok(tx), Ok(ty)) = (u32::try_from(sx), u32::try_from(sy), u32::try_from(k.x0 - region.x0), u32::try_from(k.y0 - region.y0))
            else {
                continue;
            };
            encoder.copy_texture_to_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &old.texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d { x: sx, y: sy, z: 0 },
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyTextureInfo {
                    texture: &r.texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d { x: tx, y: ty, z: 0 },
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::Extent3d { width: k.width(), height: k.height(), depth_or_array_layers: 1 },
            );
            self.recorded += 1;
            filled.push(k);
        }
        if filled.is_empty() {
            return Vec::new();
        }
        // Tile writes to the page must now follow the copies in the encoder.
        r.ordered = true;
        // The old pages lie in different cells, so the copied rects don't overlap: a tile is
        // filled when the parts of it they cover add up to the whole tile.
        let covered: Vec<TileCoord> = region
            .tiles()
            .filter(|c| {
                let t = c.rect();
                filled.iter().map(|k| t.intersect(k).size().area()).sum::<u64>() == t.size().area()
            })
            .collect();
        for &c in &covered {
            if let Some(t) = surface.tile(c) {
                r.tiles.insert(c, t.clone());
            }
        }
        stats.tiles_moved = stats.tiles_moved.saturating_add(covered.len());
        covered
    }

    /// End of a render: the old pages of moved layers are no longer needed.
    pub(crate) fn finish_moves(&mut self) {
        self.moving.clear();
    }
}
