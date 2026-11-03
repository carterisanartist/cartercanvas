import XCTest

/// The photo library end to end, through real touches (automation may not run file commands):
/// the Home screen's Choose a Photo shows the system picker (no permission prompt), the picked
/// original opens as a document and is kept in Documents › Photos, and Save to Photos (from the
/// command search) adds the document to the library. The simulator's sample photos are the
/// library. Positions are the iPhone 17 Pro Max's (440 × 956 pt).
///
/// Save to Photos needs add-only access; grant it before the run so no prompt interrupts:
/// `xcrun simctl privacy <udid> grant photos-add com.carterware.cartercanvas`.
final class PhotoLibraryTests: XCTestCase {
    private static let port: UInt16 = 47614
    private static let token = "cc" + String(repeating: "4", count: 62)

    private var app: XCUIApplication!
    private var control: ControlClient!

    override func setUpWithError() throws {
        continueAfterFailure = false
        app = XCUIApplication()
        app.launchEnvironment["CARTERCANVAS_CONTROL_PORT"] = "\(Self.port)"
        app.launchEnvironment["CARTERCANVAS_CONTROL_TOKEN"] = Self.token
        app.launch()
        control = try ControlClient.connect(port: Self.port, token: Self.token, timeout: 60)
        if try !documents().isEmpty {
            try control.run("file.closeAll", ["save": false])
        }
        // An empty Recent list, so the Home screen's buttons sit where this test taps.
        try control.run("prefs.set", ["path": "fileHandling.recentFiles", "value": [String]()])
        Thread.sleep(forTimeInterval: 0.5)
    }

    private var isPhone: Bool { UIDevice.current.userInterfaceIdiom == .phone }

    /// A point in the window, in points from its top left corner.
    private func at(_ x: CGFloat, _ y: CGFloat) -> XCUICoordinate {
        app.windows.firstMatch.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: x, dy: y))
    }

    override func tearDownWithError() throws {
        control?.close()
        app?.terminate()
    }

    private func session() throws -> [String: Any] {
        try control.call("ui.inspect")["session"] as? [String: Any] ?? [:]
    }

    private func documents() throws -> [[String: Any]] {
        try session()["documents"] as? [[String: Any]] ?? []
    }

    private func status() throws -> (String, Bool) {
        let ui = try control.call("ui.inspect")
        return (ui["status"] as? String ?? "", ui["statusError"] as? Bool ?? false)
    }

    private func eventually(_ what: String, timeout: TimeInterval = 20, _ condition: () throws -> Bool) throws {
        let deadline = Date().addingTimeInterval(timeout)
        while Date() < deadline {
            if try condition() { return }
            Thread.sleep(forTimeInterval: 0.2)
        }
        XCTFail("timed out waiting for \(what); status: \((try? status())?.0 ?? "?")")
    }

    func testOpenFromPhotosOpensThePickedOriginal() throws {
        guard isPhone else { throw XCTSkip("positions are the phone's") }
        at(220, 490).tap()
        // The picker's grid: the simulator's sample photos.
        let photo = app.images.matching(NSPredicate(format: "label BEGINSWITH 'Photo'")).firstMatch
        XCTAssertTrue(photo.waitForExistence(timeout: 15), "the system photo picker shows the library")
        // The picker's cells report themselves unhittable; tap where they are.
        photo.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).tap()
        let confirm = ["Add", "Done", "Open"].lazy.map { self.app.buttons[$0] }.first { $0.exists }
        if let confirm { confirm.tap() } else { app.navigationBars.buttons.allElementsBoundByIndex.last?.tap() }
        try eventually("the picked photo to open") { try documents().count == 1 }
        let (text, failed) = try status()
        XCTAssertFalse(failed, text)
        let path = try documents().first?["path"] as? String ?? ""
        XCTAssertTrue(path.contains("/Documents/Photos/"), "the original is kept in Documents › Photos: \(path)")
    }

    func testSaveToPhotosAddsTheDocumentToTheLibrary() throws {
        guard isPhone else { throw XCTSkip("positions are the phone's") }
        try control.run("file.new", ["width": 640, "height": 480, "background": "white"])
        Thread.sleep(forTimeInterval: 0.5)
        // The title bar's search: find the command and run it.
        at(277, 85).tap()
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 5), "the search field brings up the keyboard")
        _ = try control.call("ui.type", ["text": "Save to Photos"])
        Thread.sleep(forTimeInterval: 0.5)
        let keyboard = app.keyboards.firstMatch
        let enter = ["Done", "done", "Return", "return", "Go", "go"].lazy.map { keyboard.buttons[$0] }.first { $0.exists }
        XCTAssertNotNil(enter, "the keyboard has a Return key: \(keyboard.buttons.allElementsBoundByIndex.map(\.label))")
        enter?.tap()
        let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")
        let allow = springboard.alerts.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Allow'")).firstMatch
        if allow.waitForExistence(timeout: 3) { allow.tap() }
        try eventually("Saved to Photos") { try status().0 == "Saved to Photos" }
        XCTAssertFalse(try status().1)
    }
}
