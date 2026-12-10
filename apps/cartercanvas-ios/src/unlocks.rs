//! One-time micro unlocks and gallery credits for CarterCanvas (StoreKit via the host).
//!
//! Non-consumables: Canon CR3 / Apple RAW develop, watermark packs, export LUT packs, batch rename.
//! Consumable: client gallery share-link credits.

#![allow(dead_code)] // Wired from FFI / paywall as those land.

use std::sync::{Mutex, OnceLock, PoisonError};

/// App Store product ids (must match `CarterCanvas.storekit` / ASC).
pub mod product {
    pub const CR3: &str = "com.carterware.cartercanvas.cr3";
    pub const WATERMARK: &str = "com.carterware.cartercanvas.watermark";
    pub const LUT_PACK: &str = "com.carterware.cartercanvas.lutpack";
    pub const BATCH_RENAME: &str = "com.carterware.cartercanvas.rename";
    /// Consumable: one credit = one client gallery share link.
    pub const GALLERY_CREDIT: &str = "com.carterware.cartercanvas.gallerycredit";
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Unlock {
    Cr3,
    Watermark,
    LutPack,
    BatchRename,
}

impl Unlock {
    pub const ALL: [Unlock; 4] = [Unlock::Cr3, Unlock::Watermark, Unlock::LutPack, Unlock::BatchRename];

    pub fn product_id(self) -> &'static str {
        match self {
            Unlock::Cr3 => product::CR3,
            Unlock::Watermark => product::WATERMARK,
            Unlock::LutPack => product::LUT_PACK,
            Unlock::BatchRename => product::BATCH_RENAME,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Unlock::Cr3 => "Canon CR3 & Apple RAW",
            Unlock::Watermark => "Proof watermark pack",
            Unlock::LutPack => "Broadcast look pack",
            Unlock::BatchRename => "Batch rename & sequence",
        }
    }

    pub fn from_product_id(id: &str) -> Option<Unlock> {
        Unlock::ALL.into_iter().find(|u| u.product_id() == id)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StoreState {
    pub prices: [Option<String>; 4],
    pub gallery_price: Option<String>,
    pub message: Option<String>,
    pub busy: bool,
    /// Remaining consumable gallery credits (persisted by the host).
    pub gallery_credits: u32,
}

fn store_state() -> &'static Mutex<StoreState> {
    static S: OnceLock<Mutex<StoreState>> = OnceLock::new();
    S.get_or_init(Mutex::default)
}

fn owned() -> &'static Mutex<u8> {
    // Bitmask: Cr3=1, Watermark=2, LutPack=4, BatchRename=8
    static O: OnceLock<Mutex<u8>> = OnceLock::new();
    O.get_or_init(|| Mutex::new(0))
}

fn bit(u: Unlock) -> u8 {
    match u {
        Unlock::Cr3 => 1,
        Unlock::Watermark => 2,
        Unlock::LutPack => 4,
        Unlock::BatchRename => 8,
    }
}

pub fn store() -> StoreState {
    store_state().lock().unwrap_or_else(PoisonError::into_inner).clone()
}

pub fn update_store(f: impl FnOnce(&mut StoreState)) {
    f(&mut store_state().lock().unwrap_or_else(PoisonError::into_inner));
}

pub fn set_unlocked(u: Unlock, on: bool) {
    let mut mask = owned().lock().unwrap_or_else(PoisonError::into_inner);
    if on {
        *mask |= bit(u);
    } else {
        *mask &= !bit(u);
    }
}

pub fn unlocked(u: Unlock) -> bool {
    let mask = *owned().lock().unwrap_or_else(PoisonError::into_inner);
    mask & bit(u) != 0
}

/// CR3 / CIRAW path needs the CR3 unlock (or a debug override for tests).
pub fn cr3_allowed() -> bool {
    unlocked(Unlock::Cr3) || std::env::var_os("CARTERCANVAS_UNLOCK_CR3").is_some()
}

pub fn set_gallery_credits(n: u32) {
    update_store(|s| s.gallery_credits = n);
}

/// Spend one gallery credit; `false` when none left.
pub fn spend_gallery_credit() -> bool {
    let mut s = store_state().lock().unwrap_or_else(PoisonError::into_inner);
    if s.gallery_credits == 0 {
        return false;
    }
    s.gallery_credits -= 1;
    true
}

/// Ask the host StoreKit code to buy or restore (no-op if the host has no `store` callback).
pub fn request_store(callbacks: &crate::callbacks::Callbacks, action: crate::callbacks::StoreAction) -> bool {
    callbacks.store(action)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unlock_bits_are_independent() {
        for u in Unlock::ALL {
            set_unlocked(u, false);
        }
        assert!(!unlocked(Unlock::Cr3));
        set_unlocked(Unlock::Cr3, true);
        assert!(unlocked(Unlock::Cr3));
        assert!(!unlocked(Unlock::Watermark));
        set_unlocked(Unlock::Watermark, true);
        assert!(unlocked(Unlock::Cr3) && unlocked(Unlock::Watermark));
        set_unlocked(Unlock::Cr3, false);
        assert!(!unlocked(Unlock::Cr3) && unlocked(Unlock::Watermark));
        for u in Unlock::ALL {
            set_unlocked(u, false);
        }
    }

    #[test]
    fn gallery_credits_spend_down() {
        set_gallery_credits(2);
        assert!(spend_gallery_credit());
        assert_eq!(store().gallery_credits, 1);
        assert!(spend_gallery_credit());
        assert!(!spend_gallery_credit());
        assert_eq!(store().gallery_credits, 0);
    }

    #[test]
    fn product_ids_parse_round_trip() {
        for u in Unlock::ALL {
            assert_eq!(Unlock::from_product_id(u.product_id()), Some(u));
        }
        assert_eq!(Unlock::from_product_id("nope"), None);
    }
}
