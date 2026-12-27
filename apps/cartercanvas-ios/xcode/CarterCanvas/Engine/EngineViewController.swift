import CarterCanvasEngine
import os
import UIKit
import UniformTypeIdentifiers

/// Owns the engine: creates it on the Metal view's layer, ticks it from a display link, and
/// forwards lifecycle, keyboard and file events to it.
final class EngineViewController: UIViewController {
    private(set) var engine: OpaquePointer?
    let canvasView = MetalCanvasView()
    let keyInput = KeyInputView(frame: .zero)
    private(set) lazy var services = HostServices(controller: self)

    private var displayLink: CADisplayLink?
    private var callbacks = CCHostCallbacks()
    private var pendingOpen: [URL] = []
    private var startFailed = false
    private var lastSize: (UInt32, UInt32, Float, UIEdgeInsets, CGRect)?
    /// Held so the hinge handler stays alive. Typed as `UIInteraction` because `UIHingeInteraction`
    /// needs iOS 27.1 and this app still deploys to iOS 17.
    private var hinge: UIInteraction?
    private var keyRepeat: KeyRepeat?

    override var prefersStatusBarHidden: Bool { true }
    override var prefersHomeIndicatorAutoHidden: Bool { true }
    override var preferredScreenEdgesDeferringSystemGestures: UIRectEdge { .all }
    override var canBecomeFirstResponder: Bool { true }

    override func loadView() {
        view = canvasView
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        canvasView.engine = { [weak self] in self?.engine }
        keyInput.engine = { [weak self] in self?.engine }
        keyInput.presses = { [weak self] presses, down in self?.handlePresses(presses, down: down) ?? presses }
        keyInput.dismissedBySystem = { [weak self] in
            if let engine = self?.engine { cc_keyboard_hidden(engine) }
        }
        keyInput.isUserInteractionEnabled = false
        canvasView.addSubview(keyInput)
        canvasView.addInteraction(UIDropInteraction(delegate: self))
        if #available(iOS 27.1, *) {
            let hinge = UIHingeInteraction { [weak self] _, _ in
                self?.resize(force: true)
            }
            canvasView.addInteraction(hinge)
            self.hinge = hinge
        }
        NotificationCenter.default.addObserver(self, selector: #selector(keyboardFrameChanged(_:)), name: UIResponder.keyboardWillChangeFrameNotification, object: nil)
        NotificationCenter.default.addObserver(self, selector: #selector(keyboardFrameChanged(_:)), name: UIResponder.keyboardWillHideNotification, object: nil)
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        becomeFirstResponder()
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        if engine == nil {
            start()
        } else {
            resize()
        }
    }

    override func didReceiveMemoryWarning() {
        super.didReceiveMemoryWarning()
        if let engine { cc_memory_warning(engine) }
    }

    // MARK: Engine lifecycle

    private var scale: CGFloat {
        let scale = traitCollection.displayScale
        return scale > 0 ? scale : 1
    }

    override func traitCollectionDidChange(_ previousTraitCollection: UITraitCollection?) {
        super.traitCollectionDidChange(previousTraitCollection)
        if previousTraitCollection?.displayScale != traitCollection.displayScale {
            resize(force: true)
        }
    }

    override func viewSafeAreaInsetsDidChange() {
        super.viewSafeAreaInsetsDidChange()
        resize()
    }

    private func pixelSize() -> (UInt32, UInt32) {
        let s = scale
        return (UInt32(max(1, (canvasView.bounds.width * s).rounded())), UInt32(max(1, (canvasView.bounds.height * s).rounded())))
    }

    private func start() {
        guard !startFailed, canvasView.bounds.width > 0, canvasView.bounds.height > 0 else { return }
        let s = scale
        canvasView.contentScaleFactor = s
        canvasView.metalLayer.contentsScale = s
        let (w, h) = pixelSize()
        canvasView.metalLayer.drawableSize = CGSize(width: CGFloat(w), height: CGFloat(h))

        // The engine sizes its image caches from RAM; on iOS that's what this process may use
        // before the system ends it, not the device's total.
        let available = os_proc_available_memory()
        let ramMB = available > 0 ? available >> 20 : Int(ProcessInfo.processInfo.physicalMemory >> 21)
        setenv("PHOTOCRAFT_RAM_MB", String(ramMB), 0)

        callbacks = services.callbacks(userData: Unmanaged.passUnretained(self).toOpaque())
        let config = Self.directory(.applicationSupportDirectory).appendingPathComponent("CarterCanvas", isDirectory: true)
        let documents = Self.directory(.documentDirectory)
        let layer = Unmanaged.passUnretained(canvasView.metalLayer).toOpaque()
        engine = withUnsafePointer(to: &callbacks) { table in
            cc_create(layer, w, h, Float(s), config.path, documents.path, table)
        }
        guard let engine else {
            startFailed = true
            showStartFailure(log: config.appendingPathComponent("Logs/cartercanvas.log"))
            return
        }
        if ProcessInfo.processInfo.isiOSAppOnMac {
            cc_set_desktop(engine, true)
        }
        UnlockStore.shared.engine = { [weak self] in self?.engine }
        UnlockStore.shared.start()
        UnlockStore.shared.engineStarted()
        resize(force: true)
        let link = CADisplayLink(target: DisplayLinkProxy(self), selector: #selector(DisplayLinkProxy.tick(_:)))
        link.preferredFrameRateRange = CAFrameRateRange(minimum: 30, maximum: 120, preferred: 120)
        link.add(to: .main, forMode: .common)
        displayLink = link
        if !pendingOpen.isEmpty {
            open(urls: pendingOpen)
            pendingOpen.removeAll()
        }
        cc_set_focused(engine, UIApplication.shared.applicationState == .active)
        if ProcessInfo.processInfo.environment["CARTERCANVAS_TEST_SAVE_SHEET"] == "1" {
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.6) { [weak self] in
                self?.services.presentSaveSheetForUITest()
            }
        }
        if ProcessInfo.processInfo.environment["CARTERCANVAS_TEST_UNLOCK_HUD"] == "1" {
            installUnlockHud()
        }
        if ProcessInfo.processInfo.environment["CARTERCANVAS_TEST_RESTORE"] == "1" {
            DispatchQueue.main.asyncAfter(deadline: .now() + 1.0) {
                UnlockStore.shared.restore()
            }
        }
        if let openPath = ProcessInfo.processInfo.environment["CARTERCANVAS_TEST_OPEN"], !openPath.isEmpty {
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.8) { [weak self] in
                self?.open(urls: [URL(fileURLWithPath: openPath)])
            }
        }
    }

    /// UI-test only: shows which unlocks are owned so StoreKit flows can assert without a paywall UI.
    private var unlockHud: UILabel?

    private func installUnlockHud() {
        let label = UILabel()
        label.accessibilityIdentifier = "unlock.status"
        label.isAccessibilityElement = true
        label.font = .monospacedSystemFont(ofSize: 11, weight: .regular)
        label.textColor = .white
        label.backgroundColor = UIColor.black.withAlphaComponent(0.75)
        label.numberOfLines = 2
        label.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(label)
        NSLayoutConstraint.activate([
            label.leadingAnchor.constraint(equalTo: view.safeAreaLayoutGuide.leadingAnchor, constant: 8),
            label.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor, constant: 8),
            label.widthAnchor.constraint(lessThanOrEqualTo: view.widthAnchor, multiplier: 0.9),
        ])
        unlockHud = label
        refreshUnlockHud()
        Timer.scheduledTimer(withTimeInterval: 0.4, repeats: true) { [weak self] t in
            guard let self, self.unlockHud != nil else {
                t.invalidate()
                return
            }
            self.refreshUnlockHud()
        }
    }

    private func refreshUnlockHud() {
        let owned = CanvasUnlock.allCases.filter { UnlockStore.shared.owned.contains($0) }.map(\.productID).sorted().joined(separator: ",")
        let credits = UnlockStore.shared.galleryCredits
        unlockHud?.text = "unlocks:\(owned);credits:\(credits)"
        unlockHud?.accessibilityValue = unlockHud?.text
    }

    private static func directory(_ kind: FileManager.SearchPathDirectory) -> URL {
        let url = FileManager.default.urls(for: kind, in: .userDomainMask).first ?? URL(fileURLWithPath: NSTemporaryDirectory())
        try? FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        return url
    }

    private var keyboardOverlap: CGFloat = 0

    private func resize(force: Bool = false) {
        guard let engine else { return }
        let s = scale
        let (w, h) = pixelSize()
        var insets = canvasView.safeAreaInsets
        let regions = ReservedRegions.read(from: canvasView)
        insets = ReservedRegions.includingOcclusions(insets, regions.occlusions, in: canvasView.bounds)
        insets.bottom = max(insets.bottom, keyboardOverlap)
        let fold = regions.fold
        if !force, let last = lastSize, last.0 == w, last.1 == h, last.2 == Float(s), last.3 == insets, last.4 == fold { return }
        lastSize = (w, h, Float(s), insets, fold)
        canvasView.contentScaleFactor = s
        canvasView.metalLayer.contentsScale = s
        cc_resize(engine, w, h, Float(s), Float(insets.top), Float(insets.left), Float(insets.bottom), Float(insets.right))
        cc_set_fold(engine, Float(fold.origin.x), Float(fold.origin.y), Float(fold.width), Float(fold.height))
    }

    fileprivate func tick(_ link: CADisplayLink) {
        guard let engine else { return }
        // Reserved regions can change without the view resizing, when the fold becomes active.
        resize()
        _ = cc_frame(engine, CACurrentMediaTime())
    }

    func setFocused(_ focused: Bool) {
        if let engine { cc_set_focused(engine, focused) }
    }

    func enterBackground() {
        if let engine { cc_background(engine) }
    }

    func shutdown() {
        displayLink?.invalidate()
        displayLink = nil
        if let engine {
            cc_destroy(engine)
            self.engine = nil
        }
        services.stopAccessingAll()
    }

    /// Files from the Files app, share sheet or "Open in".
    func open(urls: [URL]) {
        guard !urls.isEmpty else { return }
        guard let engine else {
            pendingOpen.append(contentsOf: urls)
            return
        }
        // Unsupported camera RAW (e.g. CR3): Apple CIRAWFilter → TIFF, gated by the CR3 unlock.
        let folder = Self.directory(.documentDirectory).appendingPathComponent("AppleRAW", isDirectory: true)
        var paths: [String] = []
        for url in urls {
            guard let accessible = services.access(url) else { continue }
            if CIRAWDecoder.isLikelyUnsupportedRaw(accessible) {
                guard UnlockStore.shared.owned.contains(.cr3) || ProcessInfo.processInfo.environment["CARTERCANVAS_UNLOCK_CR3"] != nil else {
                    cc_notice(
                        engine,
                        false,
                        "“\(accessible.lastPathComponent)” needs Canon CR3 & Apple RAW ($1.99, one-time). Restore Purchases if you already bought it."
                    )
                    continue
                }
                do {
                    let developed = try CIRAWDecoder.develop(url: accessible, into: folder)
                    paths.append(developed.path)
                    cc_notice(engine, true, "Developed \(accessible.lastPathComponent) with Apple RAW.")
                } catch {
                    cc_notice(
                        engine,
                        false,
                        "Couldn't develop \(accessible.lastPathComponent). \(error.localizedDescription) Try a DNG or JPEG from the card if you need it right now."
                    )
                }
            } else {
                paths.append(accessible.path)
            }
        }
        guard !paths.isEmpty, let json = try? JSONSerialization.data(withJSONObject: paths), let text = String(data: json, encoding: .utf8) else { return }
        cc_open_paths(engine, text)
    }

    private func showStartFailure(log: URL) {
        let detail = (try? String(contentsOf: log, encoding: .utf8))?.split(separator: "\n").suffix(6).joined(separator: "\n") ?? ""
        let alert = UIAlertController(title: "CarterCanvas couldn't start", message: "The graphics engine failed to start on this device.\n\n\(detail)", preferredStyle: .alert)
        alert.addAction(UIAlertAction(title: "OK", style: .default))
        DispatchQueue.main.async { [weak self] in self?.present(alert, animated: true) }
    }

    // MARK: Keyboard

    /// Shows the keyboard a focused field wants (`CC_KEYBOARD_*`), or hides it. A value field
    /// opens on numbers and punctuation: digits, minus, the decimal point and `%`, with letters
    /// one tap away for units (`2in`).
    /// Type on the canvas (`CC_KEYBOARD_LINES`) gets a Return key that starts a new line; every
    /// other field gets Done, which finishes it and puts the keyboard away.
    func setKeyboard(_ keyboard: UInt32) {
        guard keyboard != UInt32(CC_KEYBOARD_HIDDEN) else {
            if keyInput.isFirstResponder {
                keyInput.hidingOnRequest = true
                becomeFirstResponder()
                keyInput.hidingOnRequest = false
            }
            return
        }
        let type: UIKeyboardType = keyboard == UInt32(CC_KEYBOARD_NUMBERS) ? .numbersAndPunctuation : .default
        let returnKey: UIReturnKeyType = keyboard == UInt32(CC_KEYBOARD_LINES) ? .default : .done
        if keyInput.keyboardType != type || keyInput.returnKeyType != returnKey {
            keyInput.keyboardType = type
            keyInput.returnKeyType = returnKey
            if keyInput.isFirstResponder { keyInput.reloadInputViews() }
        }
        // Another screen (a picker, the share sheet) can refuse the keyboard: the engine lets go of
        // the field, so tapping it again asks once more instead of waiting on a keyboard that never came.
        if !keyInput.isFirstResponder && !keyInput.becomeFirstResponder(), let engine {
            cc_keyboard_hidden(engine)
        }
    }

    @objc private func keyboardFrameChanged(_ note: Notification) {
        var overlap: CGFloat = 0
        if note.name != UIResponder.keyboardWillHideNotification,
           let frame = (note.userInfo?[UIResponder.keyboardFrameEndUserInfoKey] as? NSValue)?.cgRectValue {
            let local = canvasView.convert(frame, from: nil)
            overlap = max(0, canvasView.bounds.maxY - local.minY)
        }
        if overlap != keyboardOverlap {
            keyboardOverlap = overlap
            resize()
        }
    }

    override func pressesBegan(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        let unhandled = handlePresses(presses, down: true)
        if !unhandled.isEmpty { super.pressesBegan(unhandled, with: event) }
    }

    override func pressesEnded(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        let unhandled = handlePresses(presses, down: false)
        if !unhandled.isEmpty { super.pressesEnded(unhandled, with: event) }
    }

    override func pressesCancelled(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
        let unhandled = handlePresses(presses, down: false)
        if !unhandled.isEmpty { super.pressesCancelled(unhandled, with: event) }
    }

    /// Sends hardware keys to the engine; returns the presses it didn't use, for UIKit. A used
    /// press never reaches UIKit's text input, so a key types once even while the on-screen
    /// keyboard's responder is active.
    func handlePresses(_ presses: Set<UIPress>, down: Bool) -> Set<UIPress> {
        var unhandled = Set<UIPress>()
        for press in presses {
            guard let key = press.key, let engine else {
                unhandled.insert(press)
                continue
            }
            let usage = UInt32(truncatingIfNeeded: key.keyCode.rawValue)
            let flags = UInt32(truncatingIfNeeded: key.modifierFlags.rawValue)
            if !down, keyRepeat?.usage == usage { stopRepeat() }
            if cc_key(engine, usage, down, flags, false, down ? key.characters : nil) {
                if down { startRepeat(usage: usage, flags: flags, text: key.characters) }
            } else {
                cc_modifiers(engine, flags)
                unhandled.insert(press)
            }
        }
        return unhandled
    }

    /// UIKit doesn't repeat held keys for `pressesBegan`; arrows, Delete and brush-size keys
    /// repeat like on a Mac.
    private func startRepeat(usage: UInt32, flags: UInt32, text: String) {
        stopRepeat()
        let modifierUsages: ClosedRange<UInt32> = 0xE0...0xE7
        guard !modifierUsages.contains(usage) else { return }
        let r = KeyRepeat(usage: usage, flags: flags, text: text)
        r.timer = Timer.scheduledTimer(withTimeInterval: 0.42, repeats: false) { [weak self] _ in
            guard let self, self.keyRepeat === r else { return }
            r.timer = Timer.scheduledTimer(withTimeInterval: 1.0 / 30.0, repeats: true) { [weak self] _ in
                guard let self, let engine = self.engine, self.keyRepeat === r else { return }
                _ = cc_key(engine, r.usage, true, r.flags, true, r.text)
            }
        }
        keyRepeat = r
    }

    private func stopRepeat() {
        keyRepeat?.timer?.invalidate()
        keyRepeat = nil
    }
}

// MARK: Drag and drop

/// Photos and documents dragged in from Files, Photos or another app open as documents, like a
/// drop on the desktop app's window.
extension EngineViewController: UIDropInteractionDelegate {
    static let droppableTypes: [UTType] = [.image, UTType("com.carterware.cartercanvas.pcraft") ?? .data]

    func dropInteraction(_ interaction: UIDropInteraction, canHandle session: UIDropSession) -> Bool {
        session.hasItemsConforming(toTypeIdentifiers: Self.droppableTypes.map(\.identifier))
    }

    func dropInteraction(_ interaction: UIDropInteraction, sessionDidUpdate session: UIDropSession) -> UIDropProposal {
        UIDropProposal(operation: session.localDragSession == nil ? .copy : .cancel)
    }

    func dropInteraction(_ interaction: UIDropInteraction, performDrop session: UIDropSession) {
        let folder = Self.dropFolder()
        let group = DispatchGroup()
        let lock = NSLock()
        var copied: [(Int, URL)] = []
        for (index, item) in session.items.enumerated() {
            let provider = item.itemProvider
            guard let type = Self.droppableTypes.lazy.compactMap({ t in provider.registeredTypeIdentifiers.first { UTType($0)?.conforms(to: t) == true } }).first else { continue }
            group.enter()
            // The provider's file is deleted when the handler returns, so copy it out first.
            provider.loadFileRepresentation(forTypeIdentifier: type) { url, _ in
                defer { group.leave() }
                guard let url else { return }
                let name = provider.suggestedName.flatMap { Self.fileName($0, like: url) } ?? url.lastPathComponent
                lock.lock()
                defer { lock.unlock() }
                let target = Self.unique(folder.appendingPathComponent(name))
                do {
                    try FileManager.default.copyItem(at: url, to: target)
                    copied.append((index, target))
                } catch {
                    os_log(.error, "CarterCanvas couldn't copy a dropped file: %{public}@", error.localizedDescription)
                }
            }
        }
        group.notify(queue: .main) { [weak self] in
            self?.open(urls: copied.sorted { $0.0 < $1.0 }.map(\.1))
        }
    }

    /// Dropped files are copied into the app's Documents (On My iPhone › CarterCanvas › Dropped in
    /// Files), so saving the opened document keeps working after the drag source is gone.
    private static func dropFolder() -> URL {
        let folder = directory(.documentDirectory).appendingPathComponent("Dropped", isDirectory: true)
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        return folder
    }

    /// The provider's suggested name, with the delivered file's extension when it has none.
    private static func fileName(_ suggested: String, like url: URL) -> String? {
        let cleaned = suggested.replacingOccurrences(of: "/", with: "-").replacingOccurrences(of: ":", with: "-").trimmingCharacters(in: .whitespacesAndNewlines)
        guard !cleaned.isEmpty, cleaned != ".", cleaned != ".." else { return nil }
        let ext = url.pathExtension
        return (cleaned as NSString).pathExtension.isEmpty && !ext.isEmpty ? "\(cleaned).\(ext)" : cleaned
    }

    private static func unique(_ url: URL) -> URL {
        guard FileManager.default.fileExists(atPath: url.path) else { return url }
        let stem = url.deletingPathExtension().lastPathComponent, ext = url.pathExtension, dir = url.deletingLastPathComponent()
        for n in 2...999 {
            let candidate = dir.appendingPathComponent(ext.isEmpty ? "\(stem) \(n)" : "\(stem) \(n).\(ext)")
            if !FileManager.default.fileExists(atPath: candidate.path) { return candidate }
        }
        return dir.appendingPathComponent(UUID().uuidString + (ext.isEmpty ? "" : ".\(ext)"))
    }
}

private final class KeyRepeat {
    let usage: UInt32
    let flags: UInt32
    let text: String
    var timer: Timer?

    init(usage: UInt32, flags: UInt32, text: String) {
        self.usage = usage
        self.flags = flags
        self.text = text
    }
}

/// Breaks the display link's strong reference to its target.
private final class DisplayLinkProxy {
    weak var controller: EngineViewController?

    init(_ controller: EngineViewController) {
        self.controller = controller
    }

    @objc func tick(_ link: CADisplayLink) {
        guard let controller else {
            link.invalidate()
            return
        }
        controller.tick(link)
    }
}
