import CarterCanvasEngine
import StoreKit

/// One-time unlocks + gallery credits. Product ids match `unlocks.rs` / `CarterCanvas.storekit`.
enum CanvasUnlock: CaseIterable {
    case cr3, watermark, lutPack, batchRename

    var productID: String {
        switch self {
        case .cr3: return "com.carterware.cartercanvas.cr3"
        case .watermark: return "com.carterware.cartercanvas.watermark"
        case .lutPack: return "com.carterware.cartercanvas.lutpack"
        case .batchRename: return "com.carterware.cartercanvas.rename"
        }
    }

    var name: String {
        switch self {
        case .cr3: return "Canon CR3 & Apple RAW"
        case .watermark: return "Proof watermark pack"
        case .lutPack: return "Broadcast look pack"
        case .batchRename: return "Batch rename & sequence"
        }
    }

    init?(productID: String) {
        guard let u = CanvasUnlock.allCases.first(where: { $0.productID == productID }) else { return nil }
        self = u
    }

    @MainActor
    func tell(_ engine: OpaquePointer?, unlocked: Bool) {
        cc_set_unlock(engine, productID, unlocked)
    }

    @MainActor
    func tellPrice(_ engine: OpaquePointer?, price: String) {
        cc_set_unlock_price(engine, productID, price)
    }
}

private let galleryProductID = "com.carterware.cartercanvas.gallerycredit"

@MainActor
final class UnlockStore {
    static let shared = UnlockStore()

    var engine: () -> OpaquePointer? = { nil }

    private var products: [String: Product] = [:]
    private var updates: Task<Void, Never>?
    private(set) var owned: Set<CanvasUnlock> = []
    private(set) var galleryCredits: Int = 0

    private init() {}

    func start() {
        guard updates == nil else { return }
        updates = Task { [weak self] in
            for await result in Transaction.updates {
                await self?.handle(result)
            }
        }
        Task {
            await refreshEntitlements()
            await loadProducts()
        }
    }

    func engineStarted() {
        for unlock in CanvasUnlock.allCases {
            unlock.tell(engine(), unlocked: owned.contains(unlock))
            if let product = products[unlock.productID] {
                unlock.tellPrice(engine(), price: product.displayPrice)
            }
        }
        cc_set_gallery_credits(engine(), Int32(galleryCredits))
        if let g = products[galleryProductID] {
            cc_set_unlock_price(engine(), galleryProductID, g.displayPrice)
        }
    }

    func buy(_ unlock: CanvasUnlock) {
        Task { await purchase(unlock.productID, unlockName: unlock.name) }
    }

    func buyGalleryCredit() {
        Task { await purchase(galleryProductID, unlockName: "Client gallery credit") }
    }

    func restore() {
        Task { await restorePurchases() }
    }

    /// Rust `CC_STORE_*` / `StoreAction` → buy or restore (CarterCut `UnlockStore.perform` pattern).
    func perform(_ action: UInt32) {
        Task {
            switch action {
            case UInt32(CC_STORE_RESTORE): await restorePurchases()
            case UInt32(CC_STORE_BUY_CR3): await purchase(CanvasUnlock.cr3.productID, unlockName: CanvasUnlock.cr3.name)
            case UInt32(CC_STORE_BUY_WATERMARK): await purchase(CanvasUnlock.watermark.productID, unlockName: CanvasUnlock.watermark.name)
            case UInt32(CC_STORE_BUY_LUT): await purchase(CanvasUnlock.lutPack.productID, unlockName: CanvasUnlock.lutPack.name)
            case UInt32(CC_STORE_BUY_RENAME): await purchase(CanvasUnlock.batchRename.productID, unlockName: CanvasUnlock.batchRename.name)
            case UInt32(CC_STORE_BUY_GALLERY): await purchase(galleryProductID, unlockName: "Client gallery credit")
            default: break
            }
        }
    }

    private func loadProducts() async {
        var ids = CanvasUnlock.allCases.map(\.productID)
        ids.append(galleryProductID)
        do {
            for product in try await Product.products(for: ids) {
                products[product.id] = product
                if let unlock = CanvasUnlock(productID: product.id) {
                    unlock.tellPrice(engine(), price: product.displayPrice)
                } else if product.id == galleryProductID {
                    cc_set_unlock_price(engine(), galleryProductID, product.displayPrice)
                }
            }
        } catch {
            NSLog("CarterCanvas: loading IAPs failed: \(error.localizedDescription)")
        }
    }

    private func refreshEntitlements() async {
        var now: Set<CanvasUnlock> = []
        var credits = 0
        for await result in Transaction.currentEntitlements {
            guard case let .verified(t) = result, t.revocationDate == nil else { continue }
            if let unlock = CanvasUnlock(productID: t.productID) {
                now.insert(unlock)
            } else if t.productID == galleryProductID {
                // Consumables aren't in currentEntitlements long-term; host keeps its own balance.
                credits += 1
            }
        }
        for unlock in CanvasUnlock.allCases {
            setOwned(unlock, now.contains(unlock))
        }
        // Prefer the persisted credit balance from the engine/UserDefaults over naive count.
        if credits > galleryCredits {
            galleryCredits = credits
            cc_set_gallery_credits(engine(), Int32(galleryCredits))
        }
    }

    private func setOwned(_ unlock: CanvasUnlock, _ on: Bool) {
        if on { owned.insert(unlock) } else { owned.remove(unlock) }
        unlock.tell(engine(), unlocked: on)
    }

    private func handle(_ result: VerificationResult<Transaction>) async {
        guard case let .verified(t) = result else { return }
        if let unlock = CanvasUnlock(productID: t.productID) {
            if t.revocationDate == nil {
                setOwned(unlock, true)
            } else {
                await refreshEntitlements()
            }
        } else if t.productID == galleryProductID, t.revocationDate == nil {
            galleryCredits += 1
            cc_set_gallery_credits(engine(), Int32(galleryCredits))
        }
        await t.finish()
    }

    private func purchase(_ productID: String, unlockName: String) async {
        cc_store_busy(engine(), true)
        if products[productID] == nil { await loadProducts() }
        guard let product = products[productID] else {
            cc_store_message(engine(), "The App Store isn't reachable right now. Check your connection and try again.")
            return
        }
        do {
            switch try await product.purchase() {
            case let .success(verification):
                switch verification {
                case let .verified(t):
                    await t.finish()
                    if let unlock = CanvasUnlock(productID: productID) {
                        setOwned(unlock, true)
                    } else if productID == galleryProductID {
                        galleryCredits += 1
                        cc_set_gallery_credits(engine(), Int32(galleryCredits))
                    }
                    cc_store_busy(engine(), false)
                case let .unverified(_, error):
                    cc_store_message(engine(), "The App Store couldn't verify the purchase: \(error.localizedDescription)")
                }
            case .userCancelled:
                cc_store_message(engine(), nil)
            case .pending:
                cc_store_message(engine(), "The purchase is waiting for approval. \(unlockName) unlocks when it's approved.")
            @unknown default:
                cc_store_message(engine(), nil)
            }
        } catch StoreKitError.userCancelled {
            cc_store_message(engine(), nil)
        } catch {
            cc_store_message(engine(), "The purchase didn't go through: \(error.localizedDescription)")
        }
    }

    private func restorePurchases() async {
        cc_store_busy(engine(), true)
        do {
            try await AppStore.sync()
        } catch StoreKitError.userCancelled {
            cc_store_message(engine(), nil)
            return
        } catch {
            cc_store_message(engine(), "Couldn't reach the App Store to restore: \(error.localizedDescription)")
            return
        }
        let before = owned
        await refreshEntitlements()
        if owned.isEmpty {
            cc_store_message(engine(), "This Apple ID hasn't bought any unlocks yet.")
        } else if owned == before {
            let names = CanvasUnlock.allCases.filter { owned.contains($0) }.map(\.name).joined(separator: ", ")
            cc_store_message(engine(), "\(names) already unlocked on this Apple ID.")
        }
    }
}
