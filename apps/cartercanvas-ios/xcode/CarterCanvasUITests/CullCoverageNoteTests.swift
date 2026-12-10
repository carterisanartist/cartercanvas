import XCTest

/// Cull / rename / import-resume live in `cartercanvas-ios` Rust (`cull.rs`) with lib tests.
/// There is not yet a Home cull grid in the egui UI, so UI automation cannot exercise Pick/Reject
/// gestures. This test documents that gap for media-staff coverage reviews.
final class CullCoverageNoteTests: XCTestCase {
    func testCullGestureUiNotYetInShell() throws {
        throw XCTSkip(
            "Cull session engine is covered by cargo test -p cartercanvas-ios --lib cull::; wire Home grid UI before adding Pick/Reject UITests."
        )
    }
}
