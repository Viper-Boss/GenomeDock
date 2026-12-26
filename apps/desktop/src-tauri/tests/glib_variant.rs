// SPDX-License-Identifier: AGPL-3.0-only
#![cfg(target_os = "linux")]

use glib::{variant::ToVariant, Variant};

// RUSTSEC-2024-0429. Exercise the same optimized glib as the Linux desktop.
#[test]
fn string_array_iteration_preserves_borrowed_values() {
    let words = ["first", "", "基因组", "δ", "last"];
    let v = Variant::array_from_iter::<String>(words.iter().map(|s| s.to_variant()));
    let iter = || v.array_iter_str().unwrap();
    let mut both = iter();
    assert_eq!(both.next(), Some("first"));
    assert_eq!(both.next_back(), Some("last"));
    assert_eq!(both.nth(1), Some("基因组"));
    assert_eq!(both.next_back(), Some("δ"));
    assert_eq!(both.next(), None);
    assert_eq!(iter().nth_back(3), Some(""));
    assert_eq!(iter().last(), Some("last"));
}
