use emberkv::Store;
use std::fs::OpenOptions;
use std::io::{Read, Seek, SeekFrom, Write};
use tempfile::tempdir;

#[test]
fn persists_crud_operations_across_restarts() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("data.ekv");

    {
        let mut store = Store::open(&path).unwrap();
        store.set("language", "Rust").unwrap();
        store.set("language", "rust").unwrap();
        store.set("temporary", "value").unwrap();
        assert!(store.delete("temporary").unwrap());
        assert!(!store.delete("missing").unwrap());
    }

    let mut reopened = Store::open(&path).unwrap();
    assert_eq!(reopened.get("language").unwrap(), Some(b"rust".to_vec()));
    assert_eq!(reopened.get("temporary").unwrap(), None);
    assert_eq!(reopened.stats().unwrap().live_keys, 1);
}

#[test]
fn truncates_an_incomplete_trailing_record() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("data.ekv");

    let valid_len = {
        let mut store = Store::open(&path).unwrap();
        store.set("safe", "value").unwrap();
        store.stats().unwrap().log_bytes
    };
    OpenOptions::new()
        .append(true)
        .open(&path)
        .unwrap()
        .write_all(b"EKV1\0")
        .unwrap();

    let mut reopened = Store::open(&path).unwrap();
    assert_eq!(reopened.get("safe").unwrap(), Some(b"value".to_vec()));
    assert_eq!(reopened.stats().unwrap().log_bytes, valid_len);
}

#[test]
fn rejects_checksum_corruption() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("data.ekv");
    {
        let mut store = Store::open(&path).unwrap();
        store.set("key", "value").unwrap();
    }

    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(&path)
        .unwrap();
    file.seek(SeekFrom::End(-1)).unwrap();
    let mut byte = [0];
    file.read_exact(&mut byte).unwrap();
    file.seek(SeekFrom::End(-1)).unwrap();
    file.write_all(&[byte[0] ^ 0xff]).unwrap();
    drop(file);

    let error = Store::open(&path)
        .err()
        .expect("corruption should be rejected");
    assert!(error.to_string().contains("checksum mismatch"));
}

#[test]
fn compaction_reclaims_stale_records() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("data.ekv");
    let mut store = Store::open(&path).unwrap();

    for version in 0..20 {
        for key in 0..50 {
            store
                .set(format!("key-{key}"), format!("version-{version}"))
                .unwrap();
        }
    }
    let before = store.stats().unwrap().log_bytes;
    store.compact().unwrap();
    let after = store.stats().unwrap().log_bytes;

    assert!(after < before / 10);
    assert_eq!(store.stats().unwrap().live_keys, 50);
    assert_eq!(store.get("key-7").unwrap(), Some(b"version-19".to_vec()));
    drop(store);

    let mut reopened = Store::open(&path).unwrap();
    assert_eq!(reopened.get("key-7").unwrap(), Some(b"version-19".to_vec()));
}
