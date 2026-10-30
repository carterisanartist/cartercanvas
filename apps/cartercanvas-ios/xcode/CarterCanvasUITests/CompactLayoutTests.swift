import XCTest

/// The phone layout through real touches: the canvas alone across the screen, panels opened one
/// at a time as a sheet from the tabs along the bottom, and the menus behind one title. Checked
/// through the control channel. Positions are the iPhone 17 Pro Max's (440 × 956 pt).
final class CompactLayoutTests: XCTestCase {
    private static let port: UInt16 = 47612
    private static let token = "cc" + String(repeating: "2", count: 62)

    private var app: XCUIApplication!
    private var control: ControlClient!

    override func setUpWithError() throws {
        continueAfterFailure = false
        app = XCUIApplication()
        app.launchEnvironment["CARTERCANVAS_CONTROL_PORT"] = "\(Self.port)"
        app.launchEnvironment["CARTERCANVAS_CONTROL_TOKEN"] = Self.token
        app.launch()
        control = try ControlClient.connect(port: Self.port, token: Self.token, timeout: 60)
        // Each test starts from the default panel arrangement, whatever an earlier run saved.
        try control.run("window.workspace.reset")
        try control.run("file.new", ["width": 1200, "height": 1600, "background": "white"])
        Thread.sleep(forTimeInterval: 0.5)
    }

    override func tearDownWithError() throws {
        control?.close()
        app?.terminate()
    }

    private var isPhone: Bool { UIDevice.current.userInterfaceIdiom == .phone }

    /// A point in the window, in points from its top left corner.
    private func at(_ x: CGFloat, _ y: CGFloat) -> XCUICoordinate {
        app.windows.firstMatch.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: x, dy: y))
    }

    private func inspect() throws -> [String: Any] {
        try control.call("ui.inspect")
    }

    /// The panels in the floating sheet.
    private func sheet() throws -> [String] {
        let docking = try inspect()["docking"] as? [String: Any]
        let floating = (docking?["layout"] as? [String: Any])?["floating"] as? [[String: Any]] ?? []
        return floating.flatMap { $0["panels"] as? [String] ?? [] }
    }

    private func eventually(_ what: String, timeout: TimeInterval = 5, _ condition: () throws -> Bool) throws {
        let deadline = Date().addingTimeInterval(timeout)
        while Date() < deadline {
            if try condition() { return }
            Thread.sleep(forTimeInterval: 0.1)
        }
        XCTFail("timed out waiting for \(what); the sheet held \((try? sheet()) ?? [])")
    }

    // The panel tabs along the bottom: six across the 440 pt width, in the 50 pt row above the
    // 34 pt home indicator inset.
    private let tabY: CGFloat = 897
    private let layersX: CGFloat = 37
    private let colorX: CGFloat = 183

    func testLayoutFollowsTheWidth() throws {
        XCTAssertEqual(try inspect()["compact"] as? Bool, isPhone, "phones in portrait use the compact layout, iPads the dock")
    }

    func testPanelTabsOpenOnePanelAtATimeAsASheet() throws {
        guard isPhone else { throw XCTSkip("the panel tabs are the phone layout's") }
        at(layersX, tabY).tap()
        try eventually("the Layers sheet") { try sheet().contains("layers") }
        at(colorX, tabY).tap()
        try eventually("the Color group replacing Layers in the sheet") {
            let tabs = try sheet()
            return ["color", "swatches"].allSatisfy(tabs.contains) && !tabs.contains("layers")
        }
        at(colorX, tabY).tap()
        try eventually("the sheet to close") { try sheet().isEmpty }
    }

    /// Both touch layouts keep the menus behind one button: the iPhone 17 Pro Max's positions,
    /// and the 13-inch iPad Pro's (1032 × 1376 pt).
    func testMenuButtonRunsAMenuCommand() throws {
        let (menu, file, new): ((CGFloat, CGFloat), (CGFloat, CGFloat), (CGFloat, CGFloat)) =
            isPhone ? ((70, 86), (70, 127), (289, 151)) : ((77, 26), (77, 70), (314, 70))
        // The menu button, File, then File › New….
        at(menu.0, menu.1).tap()
        Thread.sleep(forTimeInterval: 0.5)
        at(file.0, file.1).tap()
        Thread.sleep(forTimeInterval: 0.5)
        at(new.0, new.1).tap()
        try eventually("File › New's dialog") {
            let dialogs = try inspect()["dialogs"] as? [[String: Any]] ?? []
            return !dialogs.isEmpty
        }
    }
}
