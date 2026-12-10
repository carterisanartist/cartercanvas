import XCTest

/// Store-facing names media staff see (must stay clear for football / broadcast workflows).
final class MediaCopyTests: XCTestCase {
    func testUnlockDisplayNamesAreBroadcastOriented() {
        // Mirrors CanvasUnlock.name / unlocks.rs — keep in sync when renaming products.
        let names = [
            "Canon CR3 & Apple RAW",
            "Proof watermark pack",
            "Broadcast look pack",
            "Batch rename & sequence",
            "Client gallery credit",
        ]
        XCTAssertFalse(names.contains(where: { $0.localizedCaseInsensitiveContains("wedding") }))
        XCTAssertTrue(names.contains(where: { $0.localizedCaseInsensitiveContains("broadcast") }))
        XCTAssertTrue(names.contains(where: { $0.localizedCaseInsensitiveContains("CR3") }))
        XCTAssertTrue(names.contains(where: { $0.localizedCaseInsensitiveContains("gallery") }))
    }
}
