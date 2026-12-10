//! Wedding LUT pack unlock: lists bundled look names when purchased.

use crate::unlocks::{Unlock, unlocked};

/// Look ids shipped with the broadcast look pack (Camera Raw / export when unlocked).
pub const BROADCAST_LOOKS: &[&str] = &["Field Daylight", "Night Game", "Interview Soft", "Replay Punch"];

pub fn available_looks() -> Vec<&'static str> {
    if unlocked(Unlock::LutPack) {
        BROADCAST_LOOKS.to_vec()
    } else {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::unlocks::set_unlocked;

    #[test]
    fn looks_need_the_lut_unlock() {
        set_unlocked(Unlock::LutPack, false);
        assert!(available_looks().is_empty());
        set_unlocked(Unlock::LutPack, true);
        assert_eq!(available_looks().len(), BROADCAST_LOOKS.len());
        set_unlocked(Unlock::LutPack, false);
    }
}
