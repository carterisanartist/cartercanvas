import CoreImage
import Foundation
import ImageIO
import UniformTypeIdentifiers

/// Apple RAW develop (`CIRAWFilter`) for formats our Rust decoder doesn't support yet (CR3, etc.).
/// Output is a 16-bit TIFF the engine can open as a developed document.
enum CIRAWDecoder {
    enum Failure: Error, LocalizedError {
        case unsupported
        case filter
        case render
        case write(String)

        var errorDescription: String? {
            switch self {
            case .unsupported: return "This camera RAW isn't supported by Apple's RAW engine on this device."
            case .filter: return "Apple's RAW filter couldn't open that file."
            case .render: return "Apple's RAW filter couldn't develop that file."
            case .write(let m): return m
            }
        }
    }

    /// Develop `url` to a 16-bit TIFF in `folder`. Returns the output URL.
    static func develop(url: URL, into folder: URL) throws -> URL {
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let filter: CIRAWFilter
        if let f = CIRAWFilter(imageURL: url) {
            filter = f
        } else {
            let data = try Data(contentsOf: url)
            guard let f = CIRAWFilter(imageData: data) else { throw Failure.filter }
            filter = f
        }
        filter.boostAmount = 0
        guard let image = filter.outputImage else { throw Failure.render }
        let context = CIContext(options: [.workingColorSpace: CGColorSpace(name: CGColorSpace.linearSRGB) as Any])
        let extent = image.extent.integral
        guard extent.width > 1, extent.height > 1 else { throw Failure.render }
        let stem = url.deletingPathExtension().lastPathComponent
        let out = folder.appendingPathComponent("\(stem)-apple-raw.tif")
        guard let dest = CGImageDestinationCreateWithURL(out as CFURL, UTType.tiff.identifier as CFString, 1, nil) else {
            throw Failure.write("Couldn't create the TIFF destination.")
        }
        guard let cg = context.createCGImage(image, from: extent) else { throw Failure.render }
        CGImageDestinationAddImage(dest, cg, nil)
        guard CGImageDestinationFinalize(dest) else { throw Failure.write("Couldn't write the developed TIFF.") }
        return out
    }

    static func isLikelyUnsupportedRaw(_ url: URL) -> Bool {
        let ext = url.pathExtension.lowercased()
        return ["cr3", "crw", "raf", "3fr", "fff", "iiq", "mef", "mos", "nrw", "rwl", "srw", "x3f"].contains(ext)
    }
}
