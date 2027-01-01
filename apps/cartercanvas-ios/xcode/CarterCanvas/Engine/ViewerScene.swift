import CarterCanvasEngine
import UIKit

enum CanvasEngineLink {
    static var engine: () -> OpaquePointer? = { nil }
}

/// Shows the open document on the other screen, so the person across from a laptop sees the picture.
final class ViewerSceneDelegate: UIResponder, UIWindowSceneDelegate {
    var window: UIWindow?
    private var viewer: ViewerViewController?

    func scene(_ scene: UIScene, willConnectTo session: UISceneSession, options connectionOptions: UIScene.ConnectionOptions) {
        guard let windowScene = scene as? UIWindowScene else { return }
        let viewer = ViewerViewController()
        let window = UIWindow(windowScene: windowScene)
        window.rootViewController = viewer
        window.backgroundColor = .black
        window.isUserInteractionEnabled = false
        window.makeKeyAndVisible()
        self.window = window
        self.viewer = viewer
    }

    func sceneDidDisconnect(_ scene: UIScene) {
        viewer?.stop()
        viewer = nil
        window = nil
    }
}

final class ViewerViewController: UIViewController {
    private let picture = UIImageView()
    private let caption = UILabel()
    private var link: CADisplayLink?
    private var pixels = Data()

    override var prefersStatusBarHidden: Bool { true }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .black
        picture.contentMode = .scaleAspectFit
        picture.translatesAutoresizingMaskIntoConstraints = false
        caption.translatesAutoresizingMaskIntoConstraints = false
        caption.textColor = UIColor(white: 1, alpha: 0.72)
        caption.font = .systemFont(ofSize: 15, weight: .semibold)
        caption.textAlignment = .center
        caption.text = "CarterCanvas"
        view.addSubview(picture)
        view.addSubview(caption)
        NSLayoutConstraint.activate([
            picture.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            picture.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            picture.topAnchor.constraint(equalTo: view.topAnchor),
            picture.bottomAnchor.constraint(equalTo: view.bottomAnchor),
            caption.leadingAnchor.constraint(equalTo: view.layoutMarginsGuide.leadingAnchor),
            caption.trailingAnchor.constraint(equalTo: view.layoutMarginsGuide.trailingAnchor),
            caption.bottomAnchor.constraint(equalTo: view.safeAreaLayoutGuide.bottomAnchor, constant: -16),
        ])
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        guard link == nil else { return }
        let link = CADisplayLink(target: self, selector: #selector(tick))
        link.preferredFrameRateRange = CAFrameRateRange(minimum: 8, maximum: 20, preferred: 12)
        link.add(to: .main, forMode: .common)
        self.link = link
    }

    func stop() {
        link?.invalidate()
        link = nil
    }

    @objc private func tick() {
        guard let engine = CanvasEngineLink.engine() else { return }
        var width: UInt32 = 0
        var height: UInt32 = 0
        let probe = cc_viewer_frame(engine, &width, &height, nil, 0)
        guard probe == 0, width > 0, height > 0 else {
            if probe < 0 {
                picture.image = nil
                caption.isHidden = false
            }
            return
        }
        let need = Int(width) * Int(height) * 4
        if pixels.count != need { pixels = Data(count: need) }
        let wrote = pixels.withUnsafeMutableBytes { raw -> Int32 in
            guard let base = raw.bindMemory(to: UInt8.self).baseAddress else { return -1 }
            return cc_viewer_frame(engine, &width, &height, base, need)
        }
        guard wrote == 1 else { return }
        picture.image = Self.image(pixels, width: Int(width), height: Int(height))
        caption.isHidden = picture.image != nil
    }

    private static func image(_ data: Data, width: Int, height: Int) -> UIImage? {
        guard width > 0, height > 0, data.count >= width * height * 4 else { return nil }
        guard let provider = CGDataProvider(data: data as CFData) else { return nil }
        let bitmap = CGBitmapInfo.byteOrder32Big.union(CGBitmapInfo(rawValue: CGImageAlphaInfo.premultipliedLast.rawValue))
        guard let cg = CGImage(width: width, height: height, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: width * 4, space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: bitmap, provider: provider, decode: nil, shouldInterpolate: true, intent: .defaultIntent) else { return nil }
        return UIImage(cgImage: cg)
    }
}

enum ViewerAccessory {
    /// Held so the registration stays alive. Typed as Any because the class is iOS 27.
    private static var registration: Any?

    static func install(on controller: UIViewController) {
        guard registration == nil else { return }
        #if compiler(>=6.4) && !NO_DUO_SDK
        if #available(iOS 27.0, *) {
            let configuration = UISceneConfiguration(name: "Viewer", sessionRole: .windowExternalDisplayNonInteractive)
            configuration.delegateClass = ViewerSceneDelegate.self
            registration = controller.registerSceneAccessory(UISceneAccessory.externalNonInteractive(sceneConfiguration: configuration))
        }
        #endif
    }
}
