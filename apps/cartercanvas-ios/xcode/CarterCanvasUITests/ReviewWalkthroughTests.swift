import XCTest

/// The App Review walkthrough: from the Home Screen, launch CarterCanvas, open a photo (Van Gogh's
/// public-domain "Wheat Field with Cypresses", copied into the app's Documents beforehand), look at
/// its layers, add a Hue/Saturation adjustment and show its properties, paint on a new layer with
/// finger strokes, add a title, check History and export. Panel tabs, strokes and the Share button
/// are real touches; positions are the iPhone 17 Pro Max's (440 × 956 pt). Run it through the
/// `CarterCanvasReview` scheme, whose test plan keeps the screen recording
/// (see `tools/review-video.sh`).
final class ReviewWalkthroughTests: XCTestCase {
    private static let port: UInt16 = 47614
    private static let token = "cc" + String(repeating: "4", count: 62)
    static let photo = "Wheat Field with Cypresses.jpg"

    private var app: XCUIApplication!
    private var control: ControlClient!

    override func setUpWithError() throws {
        continueAfterFailure = false
        guard UIDevice.current.userInterfaceIdiom == .phone else { throw XCTSkip("positions are the iPhone layout's") }
        // the recording starts on the Home Screen and shows the app being launched
        XCUIApplication().terminate()
        XCUIDevice.shared.press(.home)
        pause(2)
        app = XCUIApplication()
        app.launchEnvironment["CARTERCANVAS_CONTROL_PORT"] = "\(Self.port)"
        app.launchEnvironment["CARTERCANVAS_CONTROL_TOKEN"] = Self.token
        app.launch()
        control = try ControlClient.connect(port: Self.port, token: Self.token, timeout: 60)
        try control.run("window.workspace.reset")
    }

    override func tearDownWithError() throws {
        control?.close()
        app?.terminate()
    }

    private func pause(_ seconds: TimeInterval) {
        Thread.sleep(forTimeInterval: seconds)
    }

    /// A point in the window, in points from its top left corner.
    private func at(_ x: CGFloat, _ y: CGFloat) -> XCUICoordinate {
        app.windows.firstMatch.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: x, dy: y))
    }

    private func history() throws -> [String] {
        try control.run("document.inspect")["history"] as? [String] ?? []
    }

    private func sheet() throws -> [String] {
        let docking = try control.call("ui.inspect")["docking"] as? [String: Any]
        let floating = (docking?["layout"] as? [String: Any])?["floating"] as? [[String: Any]] ?? []
        return floating.flatMap { $0["panels"] as? [String] ?? [] }
    }

    /// Marks in the result bundle where the system share sheet suggests people (contacts' names and
    /// photos, on a real iPhone), for `tools/redact-share-sheet.py` to blur out of the recording:
    /// the row under the sheet's header, in window points, with the window's width.
    private func markShareSheetShown(_ sheet: XCUIElement) {
        let f = sheet.frame
        let row = CGRect(x: f.minX, y: f.minY + 100, width: f.width, height: 165)
        let width = app.windows.firstMatch.frame.width
        let mark = "redact.begin \(row.minX) \(row.minY) \(row.width) \(row.height) \(width)"
        XCTContext.runActivity(named: mark) { _ in }
    }

    private func markShareSheetHidden() {
        XCTContext.runActivity(named: "redact.end") { _ in }
    }

    /// Closes the share sheet without touching the app under it. iOS 26 shows it as a popover
    /// when it has an anchor: a tap outside closes it, and its dismiss region takes that tap.
    /// Otherwise it is a sheet, dragged down by its header (its rows scroll sideways and may
    /// swallow a swipe that starts on them).
    private func dismissShareSheet(_ sheet: XCUIElement) {
        let outside = app.otherElements["PopoverDismissRegion"]
        let bottom = app.windows.firstMatch.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 1.0))
        for _ in 0..<3 where sheet.exists {
            if outside.exists {
                outside.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.25)).tap()
            } else {
                sheet.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.04)).press(forDuration: 0.05, thenDragTo: bottom, withVelocity: .fast, thenHoldForDuration: 0)
            }
            _ = sheet.waitForNonExistence(timeout: 3)
        }
        XCTAssertFalse(sheet.exists, "the share sheet closes")
    }

    private func eventually(_ what: String, timeout: TimeInterval = 10, _ condition: () throws -> Bool) throws {
        let deadline = Date().addingTimeInterval(timeout)
        while Date() < deadline {
            if try condition() { return }
            Thread.sleep(forTimeInterval: 0.1)
        }
        XCTFail("timed out waiting for \(what)")
    }

    // The panel tabs along the bottom, six across (Layers, Adjust, Properties, Color, Brushes,
    // History), in the row above the home indicator.
    private let tabY: CGFloat = 897
    private let layersX: CGFloat = 37
    private let propertiesX: CGFloat = 183
    private let historyX: CGFloat = 403

    /// Opens a panel from its tab (unless the app already opened it, as a new adjustment layer opens
    /// Properties), lets it be seen, and closes it with the same tab.
    private func showPanel(_ x: CGFloat, _ panel: String, for seconds: TimeInterval) throws {
        if try !sheet().contains(panel) {
            at(x, tabY).tap()
        }
        try eventually("the \(panel) sheet") { try sheet().contains(panel) }
        pause(seconds)
        at(x, tabY).tap()
        try eventually("the sheet to close") { try sheet().isEmpty }
        pause(0.5)
    }

    func testAppReviewWalkthrough() throws {
        pause(2)

        // a photo from the app's Documents, as Open… would bring it in from Files
        do {
            try control.call("app.open", ["path": Self.photo])
        } catch {
            throw XCTSkip("copy \(Self.photo) into the app's Documents first (tools/review-video.sh does): \(error)")
        }
        try eventually("the photo") { (try? control.run("document.inspect")) != nil }
        pause(3)

        try showPanel(layersX, "layers", for: 2.5)

        // a non-destructive colour adjustment, shown in Properties
        try control.run("layer.newAdjustmentLayer.hueSaturation", ["hue": -6, "saturation": 28])
        pause(1)
        try showPanel(propertiesX, "properties", for: 3)

        // paint on a layer of its own with the finger
        try control.run("layer.new.layer", ["name": "Paint"])
        try control.run("tools.setColors", ["foreground": "#E4002B"])
        try control.call("ui.set", ["tool": "brush", "brushSize": 60])
        pause(1)
        let before = try history().count
        at(70, 420).press(forDuration: 0.15, thenDragTo: at(330, 395))
        pause(0.6)
        at(90, 470).press(forDuration: 0.15, thenDragTo: at(300, 450))
        try eventually("the brush strokes") { try history().count >= before + 2 }
        pause(2)

        // a title
        try control.run("type.create", ["x": 1905, "y": 2750, "text": "Wheat Field", "align": "center", "size": 220, "color": "#ffffff"])
        pause(3)

        try showPanel(historyX, "history", for: 3)

        // export: the Share button renders the edit and offers it to the system share sheet
        at(408, 86).tap()
        // the system share sheet, swiped away by the sheet itself so nothing lands on the canvas
        let shareSheet = app.otherElements["ActivityListView"]
        XCTAssertTrue(shareSheet.waitForExistence(timeout: 10), "the share sheet opens")
        markShareSheetShown(shareSheet)
        pause(3)
        markShareSheetHidden()
        dismissShareSheet(shareSheet)
        pause(3)
    }
}
