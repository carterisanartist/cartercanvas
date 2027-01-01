package com.carterware.cartercanvas;

import android.content.SharedPreferences;
import android.util.Log;

import com.android.billingclient.api.AcknowledgePurchaseParams;
import com.android.billingclient.api.BillingClient;
import com.android.billingclient.api.BillingClientStateListener;
import com.android.billingclient.api.BillingFlowParams;
import com.android.billingclient.api.BillingResult;
import com.android.billingclient.api.ConsumeParams;
import com.android.billingclient.api.PendingPurchasesParams;
import com.android.billingclient.api.ProductDetails;
import com.android.billingclient.api.Purchase;
import com.android.billingclient.api.PurchasesUpdatedListener;
import com.android.billingclient.api.QueryProductDetailsParams;
import com.android.billingclient.api.QueryPurchasesParams;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;

/**
 * One-time unlocks and gallery credits through Google Play Billing. Product ids match
 * {@code unlocks.rs} and the App Store ones, so the engine's paywall works unchanged.
 */
final class BillingStore implements PurchasesUpdatedListener {
    private static final String TAG = "CarterCanvas";

    static final String CR3 = "com.carterware.cartercanvas.cr3";
    static final String WATERMARK = "com.carterware.cartercanvas.watermark";
    static final String LUT_PACK = "com.carterware.cartercanvas.lutpack";
    static final String RENAME = "com.carterware.cartercanvas.rename";
    static final String GALLERY = "com.carterware.cartercanvas.gallerycredit";
    private static final String[] UNLOCKS = {CR3, WATERMARK, LUT_PACK, RENAME};

    /** {@code StoreAction} (callbacks.rs). */
    private static final int RESTORE = 0, BUY_CR3 = 1, BUY_WATERMARK = 2, BUY_LUT = 3, BUY_RENAME = 4, BUY_GALLERY = 5;

    private final MainActivity activity;
    private final SharedPreferences prefs;
    private final BillingClient client;
    private final Map<String, ProductDetails> products = new HashMap<>();
    private final Set<String> owned = new HashSet<>();
    private boolean connected;
    private boolean restoring;

    BillingStore(MainActivity activity) {
        this.activity = activity;
        prefs = activity.getSharedPreferences("store", 0);
        client = BillingClient.newBuilder(activity)
                .setListener(this)
                .enablePendingPurchases(PendingPurchasesParams.newBuilder().enableOneTimeProducts().build())
                .enableAutoServiceReconnection()
                .build();
        for (String id : UNLOCKS) {
            if (prefs.getBoolean("owned." + id, false)) owned.add(id);
        }
    }

    void start() {
        tellEngine();
        client.startConnection(new BillingClientStateListener() {
            @Override
            public void onBillingSetupFinished(BillingResult result) {
                connected = result.getResponseCode() == BillingClient.BillingResponseCode.OK;
                if (!connected) {
                    Log.w(TAG, "Play Billing unavailable: " + result.getDebugMessage());
                    return;
                }
                activity.runOnUiThread(() -> {
                    loadProducts();
                    queryOwned();
                });
            }

            @Override
            public void onBillingServiceDisconnected() {
                connected = false;
            }
        });
    }

    void stop() {
        client.endConnection();
    }

    /** The engine is up: hand it what's known so far (cached ownership, prices, credits). */
    void engineStarted() {
        tellEngine();
        for (ProductDetails p : products.values()) tellPrice(p);
    }

    private void tellEngine() {
        for (String id : UNLOCKS) Native.setUnlock(id, owned.contains(id));
        Native.setGalleryCredits(prefs.getInt("galleryCredits", 0));
    }

    /** Back in the foreground: purchases may have completed elsewhere (another device, Play). */
    void refresh() {
        if (connected) queryOwned();
    }

    /** Keep the credits left after the engine spent some. */
    void saveCredits() {
        prefs.edit().putInt("galleryCredits", Math.max(0, Native.galleryCredits())).apply();
    }

    private void loadProducts() {
        List<QueryProductDetailsParams.Product> list = new ArrayList<>();
        for (String id : UNLOCKS) list.add(product(id));
        list.add(product(GALLERY));
        client.queryProductDetailsAsync(QueryProductDetailsParams.newBuilder().setProductList(list).build(), (result, details) -> {
            if (result.getResponseCode() != BillingClient.BillingResponseCode.OK) {
                Log.w(TAG, "product details: " + result.getDebugMessage());
                return;
            }
            List<ProductDetails> found = details.getProductDetailsList();
            activity.runOnUiThread(() -> {
                for (ProductDetails p : found) {
                    products.put(p.getProductId(), p);
                    tellPrice(p);
                }
            });
        });
    }

    private static QueryProductDetailsParams.Product product(String id) {
        return QueryProductDetailsParams.Product.newBuilder().setProductId(id).setProductType(BillingClient.ProductType.INAPP).build();
    }

    private static void tellPrice(ProductDetails p) {
        ProductDetails.OneTimePurchaseOfferDetails offer = p.getOneTimePurchaseOfferDetails();
        if (offer != null) Native.setUnlockPrice(p.getProductId(), offer.getFormattedPrice());
    }

    private void queryOwned() {
        client.queryPurchasesAsync(QueryPurchasesParams.newBuilder().setProductType(BillingClient.ProductType.INAPP).build(), (result, purchases) -> {
            if (result.getResponseCode() != BillingClient.BillingResponseCode.OK) {
                Log.w(TAG, "purchases: " + result.getDebugMessage());
                if (restoring) activity.runOnUiThread(() -> finishRestore("Google Play isn't reachable right now. Try again in a moment."));
                return;
            }
            activity.runOnUiThread(() -> {
                Set<String> now = new HashSet<>();
                for (Purchase p : purchases) {
                    if (p.getPurchaseState() == Purchase.PurchaseState.PURCHASED) now.addAll(p.getProducts());
                    handle(p, false);
                }
                for (String id : UNLOCKS) setOwned(id, now.contains(id));
                if (restoring) finishRestore(now.isEmpty() ? "No earlier purchases on this Google account." : "Purchases restored.");
            });
        });
    }

    private void finishRestore(String message) {
        restoring = false;
        Native.storeMessage(message);
        activity.scheduleFrame();
    }

    private void setOwned(String id, boolean on) {
        if (on) owned.add(id);
        else owned.remove(id);
        prefs.edit().putBoolean("owned." + id, on).apply();
        Native.setUnlock(id, on);
        activity.scheduleFrame();
    }

    void perform(int action) {
        String id;
        switch (action) {
            case RESTORE:
                if (!connected) {
                    Native.storeMessage("Google Play isn't reachable right now. Try again in a moment.");
                    return;
                }
                restoring = true;
                Native.storeBusy(true);
                queryOwned();
                return;
            case BUY_CR3:
                id = CR3;
                break;
            case BUY_WATERMARK:
                id = WATERMARK;
                break;
            case BUY_LUT:
                id = LUT_PACK;
                break;
            case BUY_RENAME:
                id = RENAME;
                break;
            case BUY_GALLERY:
                id = GALLERY;
                break;
            default:
                return;
        }
        ProductDetails details = products.get(id);
        if (!connected || details == null) {
            Native.storeMessage("Google Play isn't reachable right now. Try again in a moment.");
            activity.scheduleFrame();
            return;
        }
        List<BillingFlowParams.ProductDetailsParams> params = new ArrayList<>();
        params.add(BillingFlowParams.ProductDetailsParams.newBuilder().setProductDetails(details).build());
        BillingResult r = client.launchBillingFlow(activity, BillingFlowParams.newBuilder().setProductDetailsParamsList(params).build());
        if (r.getResponseCode() == BillingClient.BillingResponseCode.OK) {
            Native.storeBusy(true);
        } else {
            Native.storeMessage("The purchase couldn't start: " + r.getDebugMessage());
        }
        activity.scheduleFrame();
    }

    @Override
    public void onPurchasesUpdated(BillingResult result, List<Purchase> purchases) {
        activity.runOnUiThread(() -> {
            int code = result.getResponseCode();
            if (code == BillingClient.BillingResponseCode.OK && purchases != null) {
                for (Purchase p : purchases) handle(p, true);
            } else if (code == BillingClient.BillingResponseCode.USER_CANCELED) {
                Native.storeMessage(null);
            } else if (code == BillingClient.BillingResponseCode.ITEM_ALREADY_OWNED) {
                Native.storeMessage("You already own this. It's unlocked.");
                queryOwned();
            } else {
                Native.storeMessage("The purchase didn't go through: " + result.getDebugMessage());
            }
            activity.scheduleFrame();
        });
    }

    private void handle(Purchase p, boolean fresh) {
        if (p.getPurchaseState() == Purchase.PurchaseState.PENDING) {
            if (fresh) Native.storeMessage("Your purchase is pending. It unlocks as soon as Google Play confirms it.");
            return;
        }
        if (p.getPurchaseState() != Purchase.PurchaseState.PURCHASED) return;
        for (String id : p.getProducts()) {
            if (GALLERY.equals(id)) {
                consumeCredit(p);
            } else {
                setOwned(id, true);
                if (fresh) Native.storeMessage("Unlocked. Thank you!");
            }
        }
        if (!p.isAcknowledged() && !p.getProducts().contains(GALLERY)) {
            client.acknowledgePurchase(AcknowledgePurchaseParams.newBuilder().setPurchaseToken(p.getPurchaseToken()).build(),
                    r -> {
                        if (r.getResponseCode() != BillingClient.BillingResponseCode.OK) Log.w(TAG, "acknowledge: " + r.getDebugMessage());
                    });
        }
    }

    /** A gallery credit: consume it so it can be bought again, then add it to the balance. */
    private void consumeCredit(Purchase p) {
        client.consumeAsync(ConsumeParams.newBuilder().setPurchaseToken(p.getPurchaseToken()).build(), (r, token) ->
                activity.runOnUiThread(() -> {
                    if (r.getResponseCode() != BillingClient.BillingResponseCode.OK) {
                        Log.w(TAG, "consume: " + r.getDebugMessage());
                        return;
                    }
                    int credits = Math.max(0, Native.galleryCredits()) + p.getQuantity();
                    Native.setGalleryCredits(credits);
                    prefs.edit().putInt("galleryCredits", credits).apply();
                    Native.storeMessage("Gallery credit added.");
                    activity.scheduleFrame();
                }));
    }
}
