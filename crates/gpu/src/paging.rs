use super::consts::STRIDE;
use super::textures::Cell;
use super::{DeviceHealth, FieldKind, HashMap, Rect, Unsupported, fx};

/// Document pixels of page cell `c`.
pub(crate) fn cell_rect(c: Cell, page: u32) -> Rect {
    let p = page as i32;
    Rect::new(c.0.saturating_mul(p), c.1.saturating_mul(p), c.0.saturating_add(1).saturating_mul(p), c.1.saturating_add(1).saturating_mul(p))
}

/// `r` cut along the grid of `step`-sized squares (row-major).
pub(crate) fn grid_rects(r: Rect, step: u32) -> Vec<Rect> {
    let s = step.max(1) as i32;
    let mut out = Vec::new();
    let mut y = r.y0.div_euclid(s) * s;
    while y < r.y1 {
        let mut x = r.x0.div_euclid(s) * s;
        while x < r.x1 {
            out.push(Rect::new(x, y, x.saturating_add(s), y.saturating_add(s)).intersect(&r));
            x = x.saturating_add(s);
        }
        y = y.saturating_add(s);
    }
    out
}

/// `r` grown outwards to whole `step` × `step` blocks of the document grid.
pub(crate) fn align_out(r: Rect, step: u32) -> Rect {
    let s = step.max(1) as i32;
    if s == 1 || r.is_empty() {
        return r;
    }
    let up = |v: i32| v.div_euclid(s).saturating_add(i32::from(v.rem_euclid(s) != 0)).saturating_mul(s);
    Rect::new(r.x0.div_euclid(s).saturating_mul(s), r.y0.div_euclid(s).saturating_mul(s), up(r.x1), up(r.y1))
}

/// The texels of chunk `c` (rendered one texel per `step` × `step` pixels, see compose.wgsl
/// `doc_px`) whose sample pixel lies in `r` (inside `c`), chunk-local. With `step` 1 that is
/// `r` relative to `c`.
pub(crate) fn reduced_scissor(c: Rect, r: Rect, step: u32) -> Rect {
    let s = step.max(1) as i32;
    let h = s / 2;
    let ceil_div = |n: i32| -((-n).div_euclid(s));
    let axis = |lo: i32, hi: i32, c0: i32, c1: i32| {
        let n = ceil_div(c1 - c0);
        let a = ceil_div(lo - c0 - h).clamp(0, n);
        let b = if hi >= c1 { n } else { ceil_div(hi - c0 - h).clamp(0, n) };
        (a, b.max(a))
    };
    let (x0, x1) = axis(r.x0, r.x1, c.x0, c.x1);
    let (y0, y1) = axis(r.y0, r.y1, c.y0, c.y1);
    Rect::new(x0, y0, x1, y1)
}

/// Number of rectangles `grid_rects` would produce, without allocating them during preflight.
pub(crate) fn grid_rect_count(r: Rect, step: u32) -> Result<usize, Unsupported> {
    if r.is_empty() {
        return Ok(0);
    }
    let s = i64::from(step.max(1));
    let axis = |lo: i32, hi: i32| usize::try_from((i64::from(hi) - 1).div_euclid(s) - i64::from(lo).div_euclid(s) + 1).ok();
    axis(r.x0, r.x1).and_then(|x| axis(r.y0, r.y1).and_then(|y| x.checked_mul(y))).ok_or_else(|| Unsupported("GPU compositor chunk count is too large".into()))
}

/// Host length and GPU capacity for the chunk/pass uniform records, including their u32
/// dynamic binding offsets. Decline unsupported stacks before an invalid buffer faults the device.
pub(crate) fn uniform_buffer_len(chunks: usize, passes: usize, limit: u64) -> Result<usize, Unsupported> {
    let too_large = || Unsupported("GPU compositor uniform buffer is too large".into());
    let records = chunks.checked_add(passes).and_then(|n| u64::try_from(n).ok()).ok_or_else(too_large)?;
    let bytes = records.checked_mul(STRIDE).ok_or_else(too_large)?;
    if bytes > limit {
        return Err(Unsupported(format!("GPU compositor uniform buffer requires {bytes} bytes; device limit is {limit}")));
    }
    if bytes.saturating_sub(STRIDE) > u64::from(u32::MAX) {
        return Err(Unsupported("GPU compositor uniform offsets exceed u32".into()));
    }
    usize::try_from(bytes).map_err(|_| too_large())
}

/// The reach up to which each distance field must be exact (the largest any program asks for).
pub(crate) fn field_reaches(progs: &[fx::MapProgram]) -> HashMap<FieldKind, i32> {
    let mut want: HashMap<FieldKind, i32> = HashMap::new();
    for (k, r) in progs.iter().flat_map(|p| p.fields.iter()) {
        let w = want.entry(*k).or_insert(0);
        *w = (*w).max(*r);
    }
    want
}

/// Why a refresh whose layer pages don't fit GPU memory is drawn on the CPU.
pub const OVER_BUDGET: &str = "layers exceed the GPU memory budget; full refresh on the CPU";

/// Which of `pages` (LRU clock, key, bytes) to drop, least recently used first, so `incoming`
/// more bytes fit `budget` on top of the `total` held now. Callers leave out pages that must stay.
pub(crate) fn lru_victims<K>(mut pages: Vec<(u64, K, u64)>, total: u64, incoming: u64, budget: u64) -> Vec<K> {
    pages.sort_unstable_by_key(|p| p.0);
    let mut total = total;
    let mut out = Vec::new();
    for (_, k, bytes) in pages {
        if total.saturating_add(incoming) <= budget {
            break;
        }
        total = total.saturating_sub(bytes);
        out.push(k);
    }
    out
}

/// Runs `f` inside GPU error scopes and returns the first error raised.
/// Native wgpu reports validation/internal/OOM errors synchronously; where they only arrive
/// asynchronously (WebGPU) none is reported.
pub(crate) fn first_error<T>(device: &wgpu::Device, f: impl FnOnce() -> T) -> (T, Option<wgpu::Error>) {
    let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let internal = device.push_error_scope(wgpu::ErrorFilter::Internal);
    let memory = device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
    let out = f();
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    let mut error = None;
    // Scopes pop in reverse order.
    for pop in [memory.pop(), internal.pop(), validation.pop()] {
        if let std::task::Poll::Ready(Some(e)) = std::pin::pin!(pop).poll(&mut cx) {
            error.get_or_insert(e);
        }
    }
    (out, error)
}

/// Runs `f` inside the error scopes of [`first_error`], turning a reported error into
/// [`Unsupported`] instead of letting it escape to wgpu's panic handler.
///
/// Every native caller needs this, watched or not: a validation error (writing into a destroyed
/// or too-small buffer, say) is raised synchronously and never reaches the health callbacks, so a
/// watched compositor still panicked on it. WebGPU reports its errors asynchronously, long after
/// the scope has popped, so wasm relies on the health callbacks alone.
///
/// A scope also swallows the error that [`DeviceHealth`]'s uncaptured-error handler would have
/// recorded, so a reported error is handed back to `health`: a watched device must stop being
/// used and let the caller fall back to the CPU compositor.
pub(crate) fn scoped_work<T>(device: &wgpu::Device, health: Option<DeviceHealth>, f: impl FnOnce() -> Result<T, Unsupported>) -> Result<T, Unsupported> {
    // WebGPU errors arrive asynchronously; its callers still use the health callbacks.
    if cfg!(target_arch = "wasm32") {
        return f();
    }
    let (result, error) = first_error(device, f);
    match error {
        Some(error) => {
            if let Some(health) = health.as_ref() {
                health.caught(device, &error);
            }
            Err(Unsupported(format!("GPU work failed: {error}")))
        }
        None => result,
    }
}

#[cfg(test)]
mod reduced_tests {
    use super::{Rect, align_out, reduced_scissor};

    #[test]
    fn align_out_grows_to_whole_blocks() {
        assert_eq!(align_out(Rect::new(3, 5, 9, 17), 4), Rect::new(0, 4, 12, 20));
        assert_eq!(align_out(Rect::new(-3, -5, 8, 8), 4), Rect::new(-4, -8, 8, 8));
        assert_eq!(align_out(Rect::new(3, 5, 9, 17), 1), Rect::new(3, 5, 9, 17));
        assert!(align_out(Rect::EMPTY, 8).is_empty());
    }

    /// Texel `x` of a chunk starting at `c0` and `span` wide samples `c0 + min(x * s + s / 2, span - 1)`.
    fn sampled(c: Rect, r: Rect, s: u32) -> Vec<(i32, i32)> {
        let si = s as i32;
        let n = |len: u32| len.div_ceil(s) as i32;
        let mut out = Vec::new();
        for y in 0..n(c.height()) {
            for x in 0..n(c.width()) {
                let px = c.x0 + (x * si + si / 2).min(c.width() as i32 - 1);
                let py = c.y0 + (y * si + si / 2).min(c.height() as i32 - 1);
                if px >= r.x0 && px < r.x1 && py >= r.y0 && py < r.y1 {
                    out.push((x, y));
                }
            }
        }
        out
    }

    #[test]
    fn reduced_scissor_is_exactly_the_texels_sampling_inside() {
        let c = Rect::new(64, 32, 64 + 37, 32 + 21);
        for s in [1u32, 2, 4, 8] {
            for (x0, x1) in [(64, 101), (65, 70), (66, 67), (99, 101), (100, 101), (70, 70)] {
                for (y0, y1) in [(32, 53), (40, 52), (52, 53), (33, 34)] {
                    let r = Rect::new(x0, y0, x1, y1);
                    let sc = reduced_scissor(c, r, s);
                    let mut got = Vec::new();
                    for y in sc.y0..sc.y1 {
                        for x in sc.x0..sc.x1 {
                            got.push((x, y));
                        }
                    }
                    assert_eq!(got, sampled(c, r, s), "step {s} clip {r:?}");
                }
            }
        }
        assert_eq!(reduced_scissor(c, c, 1), Rect::new(0, 0, 37, 21));
        assert_eq!(reduced_scissor(c, c, 4), Rect::new(0, 0, 10, 6));
    }
}
