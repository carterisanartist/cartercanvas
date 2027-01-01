import UIKit

/// What iOS reports about a foldable scene: the side its bars take, the fold and the areas the
/// cameras and status cluster cover, in the observed view's points.
@MainActor
struct DuoScene: Equatable {
    enum Edge: UInt32 {
        case unknown = 0
        case horizontal = 1
        case left = 2
        case right = 3
    }

    var edge: Edge = .unknown
    var fold: CGRect = .zero
    var bar: CGRect = .zero
    var occlusions: [CGRect] = []

    /// The rectangles as the engine takes them: the fold, the bar, then each covered area.
    var rects: [Float] {
        ([fold, bar] + occlusions.prefix(8)).flatMap { r in
            [Float(r.minX), Float(r.minY), Float(r.width), Float(r.height)]
        }
    }

    static func read(_ view: UIView) -> DuoScene {
        var scene = DuoScene()
        #if compiler(>=6.4) && !NO_DUO_SDK
        if #available(iOS 27.1, *) {
            let rtl = view.effectiveUserInterfaceLayoutDirection == .rightToLeft
            var barEdge: NSDirectionalRectEdge?
            switch view.traitCollection.verticalBarEdge {
            case .leading:
                scene.edge = rtl ? .right : .left
                barEdge = .leading
            case .trailing:
                scene.edge = rtl ? .left : .right
                barEdge = .trailing
            default:
                // Only a folding display is laid out by the system's choice; other phones keep
                // the app's own layout.
                if !view.reservedRegions(kind: .division, options: .includeInactive).isEmpty {
                    scene.edge = .horizontal
                }
            }
            if let fold = view.reservedRegions(kind: .division).first(where: { $0.isActive }) {
                scene.fold = fold.frame
            }
            if scene.edge != .unknown {
                scene.occlusions = view.reservedRegions(kind: .occlusion).filter(\.isActive).map(\.frame)
            }
            if let barEdge {
                let insets = view.edgeInsets(for: .bar(onEdge: barEdge, extent: 44))
                scene.bar = view.bounds.inset(by: insets)
            }
        }
        #endif
        return scene
    }

    /// Safe-area insets that also clear the rounded corners beside a vertical bar.
    static func insets(for view: UIView) -> UIEdgeInsets {
        var insets = view.safeAreaInsets
        #if compiler(>=6.4) && !NO_DUO_SDK
        if #available(iOS 27.1, *), view.traitCollection.verticalBarEdge != .unspecified {
            let adapted = view.edgeInsets(for: .safeArea(cornerAdaptation: .vertical))
            insets.top = max(insets.top, min(adapted.top, 24))
            insets.bottom = max(insets.bottom, min(adapted.bottom, 34))
        }
        #endif
        return insets
    }
}

/// Watches the reserved regions of a view and reports each change. The view calls `refresh`
/// from its `updateConstraints()`, where UIKit tracks the regions read.
@MainActor
final class DuoSceneObserver {
    var changed: (() -> Void)?
    private(set) var scene = DuoScene()

    func attach(to view: UIView, changed: @escaping () -> Void) {
        self.changed = changed
        #if compiler(>=6.4) && !NO_DUO_SDK
        if #available(iOS 27.1, *) {
            view.registerForTraitChanges(UITraitCollection.systemTraitsAffectingVerticalBarEdge) { [weak self] (view: UIView, _) in
                view.setNeedsUpdateConstraints()
                self?.refresh(view)
            }
        }
        #endif
        view.setNeedsUpdateConstraints()
    }

    func refresh(_ view: UIView) {
        let next = DuoScene.read(view)
        guard next != scene else { return }
        scene = next
        changed?()
    }
}
