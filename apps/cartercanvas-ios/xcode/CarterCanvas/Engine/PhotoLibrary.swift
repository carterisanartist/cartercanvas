import CarterCanvasEngine
import os
import Photos
import PhotosUI
import UIKit
import UniformTypeIdentifiers

/// The photo library: pictures picked from it open as documents or are placed as layers (the
/// originals, copied into Documents › Photos so the documents keep working after the picker is
/// gone), and File › Save to Photos adds an export to it.
extension HostServices: PHPickerViewControllerDelegate {
    /// Shows the system photo picker for file dialog `id`; the picked originals are copied into
    /// `folder` and their paths answered. Picking needs no permission: the picker runs outside
    /// the app and hands over only what the user chose.
    func photosPicker(id: UInt64, kind: UInt32, folder: URL) {
        guard let presenter = topController() else {
            failDialog(id: id, message: "There's no window to show the photo picker in.")
            return
        }
        var config = PHPickerConfiguration(photoLibrary: .shared())
        config.filter = .images
        config.selectionLimit = Int(kind) == Int(CC_DIALOG_PHOTOS_MANY) ? 0 : 1
        config.selection = .ordered
        // The original file (HEIC, RAW, PNG…), not a JPEG made for compatibility.
        config.preferredAssetRepresentationMode = .current
        let picker = PHPickerViewController(configuration: config)
        picker.delegate = self
        photoPickers[ObjectIdentifier(picker)] = PhotoRequest(id: id, kind: kind, folder: folder)
        presenter.present(picker, animated: true)
    }

    func picker(_ picker: PHPickerViewController, didFinishPicking results: [PHPickerResult]) {
        picker.dismiss(animated: true)
        guard let request = photoPickers.removeValue(forKey: ObjectIdentifier(picker)) else { return }
        guard !results.isEmpty else {
            answer(id: request.id, kind: request.kind, paths: nil)
            return
        }
        do {
            try FileManager.default.createDirectory(at: request.folder, withIntermediateDirectories: true)
        } catch {
            failDialog(id: request.id, message: "CarterCanvas couldn't make its Photos folder: \(error.localizedDescription)")
            return
        }
        // Pictures kept in iCloud download first: show that something is happening.
        let busy = showBusy(results.count == 1 ? "Getting photo…" : "Getting \(results.count) photos…")
        let group = DispatchGroup()
        let lock = NSLock()
        var copied: [(Int, URL)] = []
        var failure: String?
        for (index, result) in results.enumerated() {
            let provider = result.itemProvider
            guard let type = Self.photoType(provider.registeredTypeIdentifiers) else {
                lock.lock()
                failure = "That picture's format can't be opened."
                lock.unlock()
                continue
            }
            group.enter()
            // The provider's file is deleted when the handler returns, so copy it out first.
            provider.loadFileRepresentation(forTypeIdentifier: type) { url, error in
                defer { group.leave() }
                lock.lock()
                defer { lock.unlock() }
                guard let url else {
                    failure = error?.localizedDescription ?? "The picture couldn't be read from the library."
                    return
                }
                do {
                    let name = Self.photoFileName(provider.suggestedName, delivered: url)
                    copied.append((index, try Self.keep(url, named: name, in: request.folder)))
                } catch {
                    os_log(.error, "CarterCanvas couldn't copy a picked photo: %{public}@", error.localizedDescription)
                    failure = error.localizedDescription
                }
            }
        }
        group.notify(queue: .main) { [weak self] in
            busy.removeFromSuperview()
            guard let self else { return }
            let paths = copied.sorted { $0.0 < $1.0 }.map(\.1.path)
            if paths.isEmpty {
                let why = failure ?? "The picture couldn't be read from the library."
                self.failDialog(id: request.id, message: "\(why) If it's stored in iCloud, check the connection and try again.")
            } else {
                self.answer(id: request.id, kind: request.kind, paths: paths)
            }
        }
    }

    /// The representation to copy: the camera's RAW when there is one (ProRAW, RAW+JPEG), then
    /// HEIC, JPEG, PNG and any other picture.
    static func photoType(_ registered: [String]) -> String? {
        let types = registered.compactMap { id in UTType(id).map { (id, $0) } }.filter { $0.1.conforms(to: .image) }
        let preferred: [UTType] = [.rawImage, .heic, .heif, .jpeg, .png, .tiff, .webP, .gif]
        for want in preferred {
            if let match = types.first(where: { $0.1.conforms(to: want) }) { return match.0 }
        }
        return types.first?.0
    }

    /// The picture's name in the library with the delivered file's extension (`IMG_0042.HEIC`).
    static func photoFileName(_ suggested: String?, delivered: URL) -> String {
        let ext = delivered.pathExtension
        let cleaned = (suggested ?? "").replacingOccurrences(of: "/", with: "-").replacingOccurrences(of: ":", with: "-").trimmingCharacters(in: .whitespacesAndNewlines)
        let stem = cleaned.isEmpty || cleaned == "." || cleaned == ".." ? delivered.deletingPathExtension().lastPathComponent : cleaned
        guard !ext.isEmpty, (stem as NSString).pathExtension.lowercased() != ext.lowercased() else { return stem }
        return "\(stem).\(ext)"
    }

    /// Copies `source` into `folder` as `name`. The same picture picked again (same name and
    /// size) reuses the earlier copy instead of filling the folder with duplicates.
    static func keep(_ source: URL, named name: String, in folder: URL) throws -> URL {
        let fm = FileManager.default
        let target = folder.appendingPathComponent(name)
        let size = { (url: URL) -> Int? in (try? fm.attributesOfItem(atPath: url.path)[.size] as? NSNumber)?.intValue }
        if fm.fileExists(atPath: target.path), let a = size(target), a == size(source) { return target }
        let stem = target.deletingPathExtension().lastPathComponent, ext = target.pathExtension
        var candidate = target
        var n = 2
        while fm.fileExists(atPath: candidate.path) {
            if let a = size(candidate), a == size(source) { return candidate }
            candidate = folder.appendingPathComponent(ext.isEmpty ? "\(stem) \(n)" : "\(stem) \(n).\(ext)")
            n += 1
            if n > 999 {
                candidate = folder.appendingPathComponent(UUID().uuidString + (ext.isEmpty ? "" : ".\(ext)"))
                break
            }
        }
        try fm.copyItem(at: source, to: candidate)
        return candidate
    }

    // MARK: Save to Photos

    /// Adds the picture at `path` to the library (asking once for add-only access) and tells
    /// the engine how it went.
    func saveToPhotos(path: String) {
        let url = URL(fileURLWithPath: path)
        PHPhotoLibrary.requestAuthorization(for: .addOnly) { [weak self] status in
            guard status == .authorized || status == .limited else {
                DispatchQueue.main.async { self?.photosDenied() }
                return
            }
            PHPhotoLibrary.shared().performChanges({
                let request = PHAssetCreationRequest.forAsset()
                request.addResource(with: .photo, fileURL: url, options: nil)
            }) { ok, error in
                DispatchQueue.main.async {
                    guard let self else { return }
                    if ok {
                        self.haptic(UInt32(CC_HAPTIC_SUCCESS))
                        self.notice(ok: true, "Saved to Photos")
                    } else {
                        self.haptic(UInt32(CC_HAPTIC_WARNING))
                        self.notice(ok: false, "Couldn't save to Photos: \(error?.localizedDescription ?? "the library refused the picture")")
                    }
                }
            }
        }
    }

    private func photosDenied() {
        notice(ok: false, "CarterCanvas isn't allowed to add to Photos")
        guard let presenter = topController() else { return }
        let alert = UIAlertController(
            title: "Allow Adding to Photos",
            message: "To save your work to Photos, turn on Photos access for CarterCanvas in Settings.",
            preferredStyle: .alert)
        alert.addAction(UIAlertAction(title: "Open Settings", style: .default) { _ in
            if let settings = URL(string: UIApplication.openSettingsURLString) { UIApplication.shared.open(settings) }
        })
        alert.addAction(UIAlertAction(title: "Not Now", style: .cancel))
        presenter.present(alert, animated: true)
    }

    func notice(ok: Bool, _ text: String) {
        guard let engine = controller?.engine else { return }
        cc_notice(engine, ok, text)
    }

    /// A small "working" badge over the app while picked pictures arrive.
    private func showBusy(_ text: String) -> UIView {
        let badge = UIView()
        guard let host = controller?.view else { return badge }
        badge.backgroundColor = UIColor(white: 0.08, alpha: 0.92)
        badge.layer.cornerRadius = 14
        badge.translatesAutoresizingMaskIntoConstraints = false
        let spinner = UIActivityIndicatorView(style: .medium)
        spinner.color = .white
        spinner.startAnimating()
        let label = UILabel()
        label.text = text
        label.textColor = .white
        label.font = .preferredFont(forTextStyle: .subheadline)
        let row = UIStackView(arrangedSubviews: [spinner, label])
        row.spacing = 10
        row.translatesAutoresizingMaskIntoConstraints = false
        badge.addSubview(row)
        host.addSubview(badge)
        NSLayoutConstraint.activate([
            row.leadingAnchor.constraint(equalTo: badge.leadingAnchor, constant: 16),
            row.trailingAnchor.constraint(equalTo: badge.trailingAnchor, constant: -16),
            row.topAnchor.constraint(equalTo: badge.topAnchor, constant: 12),
            row.bottomAnchor.constraint(equalTo: badge.bottomAnchor, constant: -12),
            badge.centerXAnchor.constraint(equalTo: host.centerXAnchor),
            badge.centerYAnchor.constraint(equalTo: host.centerYAnchor),
        ])
        return badge
    }
}

/// A photo picker waiting for its answer.
struct PhotoRequest {
    let id: UInt64
    let kind: UInt32
    let folder: URL
}
