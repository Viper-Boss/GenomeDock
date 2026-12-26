// SPDX-License-Identifier: AGPL-3.0-only
#![cfg(target_os = "linux")]

use gtk::glib::{self, variant::ToVariant, Variant};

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

#[test]
fn ffi_results_preserve_nullability_and_types() {
    assert!(glib::uuid_string_is_valid("550e8400-e29b-41d4-a716-446655440000"));
    assert!(!glib::uuid_string_is_valid("invalid"));
    let (_, host) = glib::filename_from_uri("file:///tmp/demo").unwrap();
    assert!(host.is_none());
    let (_, host) = glib::filename_from_uri("file://example.org/tmp/demo").unwrap();
    assert_eq!(host.as_deref(), Some("example.org"));
    assert!(glib::filename_from_uri("not-a-uri").is_err());
    assert!(glib::shell_unquote("'unterminated").is_err());
}

#[test]
fn truncating_an_owned_pointer_array_keeps_it_reusable() {
    let make = |s| glib::Error::new(glib::FileError::Failed, s);
    let mut items = glib::PtrSlice::from(vec![make("one"), make("two"), make("three")]);
    items.truncate(1);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].message(), "one");
    items.push(make("four"));
    assert_eq!(items.pop().unwrap().message(), "four");
    items.truncate(0);
    items.truncate(usize::MAX);
    assert!(items.is_empty());
}

#[test]
fn missing_and_invalid_values_return_typed_errors() {
    use glib::value::ToValue;
    let file = glib::KeyFile::new();
    assert!(file.double("missing", "key").is_err());
    file.set_double("group", "key", 2.5);
    assert_eq!(file.double("group", "key").unwrap(), 2.5);
    assert!(file.integer("group", "missing").is_err());
    assert!(Variant::parse(None, "'incomplete").is_err());
    let obj = glib::Object::new::<glib::Object>();
    let value = obj.to_value();
    let copy = value.clone();
    drop(value);
    assert_eq!(copy.get::<glib::Object>().unwrap(), obj);
}

#[test]
fn key_file_lookup_preserves_native_linux_paths() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    let dir = std::env::temp_dir().join(format!("gd-key-{}", glib::uuid_string_random()));
    std::fs::create_dir(&dir).unwrap();
    let file = OsStr::from_bytes(b"sample-\xff.ini");
    let path = dir.join(file);
    std::fs::write(&path, b"[group]\nkey=42\n").unwrap();
    let config = glib::KeyFile::new();
    let flags = glib::KeyFileFlags::empty();
    let result = config.load_from_dirs(file, &[&dir], flags);
    std::fs::remove_file(&path).unwrap();
    let missing = config.load_from_dirs(file, &[&dir], flags);
    std::fs::remove_dir(&dir).unwrap();
    assert_eq!(result.unwrap(), path);
    assert!(missing.is_err());
}
