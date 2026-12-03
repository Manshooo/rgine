use std::{collections::BTreeMap, fs, io::ErrorKind};

use engine_asset::{
    AssetGuid,
    pak::{Pak, write_pak},
};

#[test]
fn archives_preserve_import_guids_and_are_reproducible() {
    let tmp = tempfile::tempdir().unwrap();
    let a = AssetGuid::from_u128(90);
    let b = AssetGuid::from_u128(10);
    let first = tmp.path().join("first.pak");
    let second = tmp.path().join("second.pak");
    write_pak(&first, &BTreeMap::from([(a, vec![1, 2]), (b, vec![])])).unwrap();
    write_pak(&second, &BTreeMap::from([(b, vec![]), (a, vec![1, 2])])).unwrap();
    assert_eq!(fs::read(&first).unwrap(), fs::read(&second).unwrap());
    let pak = Pak::open(&first).unwrap();
    assert_eq!(pak.get(a).unwrap(), [1, 2]);
    assert!(pak.get(b).unwrap().is_empty());
    let missing = AssetGuid::nil();
    let error = pak.get(missing).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::NotFound);
    assert!(error.to_string().contains("first.pak"));
    assert!(error.to_string().contains(&missing.to_string()));
}

#[test]
fn invalid_archives_report_the_source_and_reason() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("broken.pak");
    write_pak(&path, &BTreeMap::from([(AssetGuid::nil(), vec![7])])).unwrap();
    let bytes = fs::read(&path).unwrap();
    let reject = |data, reason| {
        let error = Pak::mount(&path, data).err().unwrap();
        assert_eq!(error.kind(), ErrorKind::InvalidData);
        let message = error.to_string();
        assert!(
            message.contains("broken.pak") && message.contains(reason),
            "{message}"
        );
    };
    for length in 0..bytes.len() {
        reject(bytes[..length].to_vec(), "truncated");
    }
    let mut version = bytes.clone();
    version[4] = 2;
    reject(version, "unsupported archive version 2");
    let mut duplicate = bytes.clone();
    duplicate[8] = 2;
    duplicate.extend_from_slice(&bytes[12..]);
    reject(duplicate, "duplicate asset");
    let mut trailing = bytes;
    trailing.push(0);
    reject(trailing, "trailing");
}
