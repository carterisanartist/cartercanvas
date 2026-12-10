import StoreKit
import StoreKitTest
import XCTest

/// Micro unlocks through the local `CarterCanvas.storekit` (no charges).
final class UnlockStoreKitTests: XCTestCase {
    private var app: XCUIApplication!
    private var session: SKTestSession!

    private let productIDs = [
        "com.carterware.cartercanvas.cr3",
        "com.carterware.cartercanvas.watermark",
        "com.carterware.cartercanvas.lutpack",
        "com.carterware.cartercanvas.rename",
        "com.carterware.cartercanvas.gallerycredit",
    ]

    override func setUpWithError() throws {
        continueAfterFailure = false
        session = try SKTestSession(configurationFileNamed: "CarterCanvas")
        session.clearTransactions()
        session.resetToDefaultState()
        session.disableDialogs = true
    }

    override func tearDownWithError() throws {
        app?.terminate()
        session?.clearTransactions()
        session = nil
    }

    private func launch(hud: Bool = true, unlockCr3Env: Bool = false) {
        app = XCUIApplication()
        if hud {
            app.launchEnvironment["CARTERCANVAS_TEST_UNLOCK_HUD"] = "1"
        }
        if unlockCr3Env {
            app.launchEnvironment["CARTERCANVAS_UNLOCK_CR3"] = "1"
        }
        app.launch()
        XCTAssertTrue(app.wait(for: .runningForeground, timeout: 90))
    }

    private func unlockHud() -> XCUIElement {
        app.descendants(matching: .any)["unlock.status"]
    }

    private func eventuallyHud(contains needle: String, timeout: TimeInterval = 20) {
        let hud = unlockHud()
        let deadline = Date().addingTimeInterval(timeout)
        while Date() < deadline {
            if hud.waitForExistence(timeout: 0.5) {
                let text = hud.label + (hud.value as? String ?? "")
                if text.contains(needle) { return }
            }
            Thread.sleep(forTimeInterval: 0.25)
        }
        XCTFail("timed out waiting for unlock HUD to contain \(needle); saw \(unlockHud().label)")
    }

    func testStoreKitConfigurationListsEveryMicroUnlock() throws {
        // Product.products often returns [] in UI tests without the scheme's StoreKit config
        // attached to that process; SKTestSession.buyProduct validates each id in CarterCanvas.storekit.
        for id in productIDs {
            XCTAssertNoThrow(try session.buyProduct(productIdentifier: id), "missing from CarterCanvas.storekit: \(id)")
        }
        session.clearTransactions()
        session.resetToDefaultState()
    }

    func testBuyingCr3ShowsOnUnlockHud() throws {
        launch(hud: true)
        eventuallyHud(contains: "unlocks:")
        XCTAssertFalse(
            (unlockHud().value as? String ?? unlockHud().label).contains("com.carterware.cartercanvas.cr3"),
            "starts locked"
        )
        try session.buyProduct(productIdentifier: "com.carterware.cartercanvas.cr3")
        eventuallyHud(contains: "com.carterware.cartercanvas.cr3")
    }

    func testRestoreWithNoPurchasesLeavesHudEmptyOfProducts() throws {
        app = XCUIApplication()
        app.launchEnvironment["CARTERCANVAS_TEST_UNLOCK_HUD"] = "1"
        app.launchEnvironment["CARTERCANVAS_TEST_RESTORE"] = "1"
        app.launch()
        XCTAssertTrue(app.wait(for: .runningForeground, timeout: 90))
        // CARTERCANVAS_TEST_RESTORE fires UnlockStore.restore(); empty entitlements stay empty.
        eventuallyHud(contains: "unlocks:")
        Thread.sleep(forTimeInterval: 1.5)
        let text = unlockHud().value as? String ?? unlockHud().label
        for id in productIDs where id != "com.carterware.cartercanvas.gallerycredit" {
            XCTAssertFalse(text.contains(id), "no purchases yet after restore: \(text)")
        }
    }

    func testBuyWatermarkAndLutPackAccumulateOnHud() throws {
        launch(hud: true)
        try session.buyProduct(productIdentifier: "com.carterware.cartercanvas.watermark")
        eventuallyHud(contains: "com.carterware.cartercanvas.watermark")
        try session.buyProduct(productIdentifier: "com.carterware.cartercanvas.lutpack")
        eventuallyHud(contains: "com.carterware.cartercanvas.lutpack")
        eventuallyHud(contains: "com.carterware.cartercanvas.watermark")
    }
}
