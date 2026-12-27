import UIKit

/// iPhone Duo reserved regions: camera occlusions become extra safe-area insets, and the active
/// fold is passed to the engine so chrome can sit on one side of the crease.
enum ReservedRegions {
    struct Snapshot {
        var occlusions: [CGRect]
        /// Zero size when the fold is inactive or the OS is older than iOS 27.1.
        var fold: CGRect
    }

    static func read(from view: UIView) -> Snapshot {
        guard #available(iOS 27.1, *) else {
            return Snapshot(occlusions: [], fold: .zero)
        }
        let occlusions = view.reservedRegions(kind: .occlusion).map(\.frame)
        let divisions = view.reservedRegions(kind: .division)
        let fold = divisions.first(where: \.isActive)?.frame ?? .zero
        return Snapshot(occlusions: occlusions, fold: fold)
    }

    /// Grows `insets` so content stays clear of occlusion rects that sit on an edge.
    static func includingOcclusions(_ insets: UIEdgeInsets, _ occlusions: [CGRect], in bounds: CGRect) -> UIEdgeInsets {
        var out = insets
        guard bounds.width > 0, bounds.height > 0 else { return out }
        for rect in occlusions {
            let hit = rect.intersection(bounds)
            guard !hit.isNull, hit.width > 0, hit.height > 0 else { continue }
            if hit.minY <= bounds.minY + 1 {
                out.top = max(out.top, hit.maxY - bounds.minY)
            }
            if hit.maxY >= bounds.maxY - 1 {
                out.bottom = max(out.bottom, bounds.maxY - hit.minY)
            }
            if hit.minX <= bounds.minX + 1 {
                out.left = max(out.left, hit.maxX - bounds.minX)
            }
            if hit.maxX >= bounds.maxX - 1 {
                out.right = max(out.right, bounds.maxX - hit.minX)
            }
        }
        return out
    }
}
