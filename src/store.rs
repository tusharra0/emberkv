use crate::record::{self, Operation, HEADER_LEN, MAX_KEY_LEN, MAX_VALUE_LEN};
use std::collections::HashMap;
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("database corruption at byte {offset}: {reason}")]
    Corruption { offset: u64, reason: &'static str },
    #[error("keys must contain between 1 byte and 1 MiB")]
    InvalidKey,
    #[error("values cannot exceed 64 MiB")]
    ValueTooLarge,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Location {
    value_offset: u64,
    value_len: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Stats {
    pub live_keys: usize,
    pub log_bytes: u64,
}

/// A durable, single-process key-value store backed by an append-only log.
///
/// Each mutation is flushed with `sync_data` before it returns. `Store` requires
/// mutable access for reads because it seeks within the backing file; callers
/// that need shared access can place it behind a `Mutex` or `RwLock`.
pub struct Store {
    path: PathBuf,
    file: Option<File>,
    index: HashMap<Vec<u8>, Location>,
}

impl Store {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, StoreError> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            fs::create_dir_all(parent)?;
        }

        recover_interrupted_compaction(&path)?;
        let mut file = open_log(&path)?;
        let index = replay(&mut file)?;

        Ok(Self {
            path,
            file: Some(file),
            index,
        })
    }

    pub fn set(
        &mut self,
        key: impl AsRef<[u8]>,
        value: impl AsRef<[u8]>,
    ) -> Result<(), StoreError> {
        let key = key.as_ref();
        let value = value.as_ref();
        validate_key(key)?;
        if value.len() > MAX_VALUE_LEN {
            return Err(StoreError::ValueTooLarge);
        }

        let offset = self.append(Operation::Set, key, value)?;
        self.index.insert(
            key.to_vec(),
            Location {
                value_offset: offset + HEADER_LEN as u64 + key.len() as u64,
                value_len: value.len(),
            },
        );
        Ok(())
    }

    pub fn get(&mut self, key: impl AsRef<[u8]>) -> Result<Option<Vec<u8>>, StoreError> {
        let Some(location) = self.index.get(key.as_ref()).copied() else {
            return Ok(None);
        };

        let file = self.file.as_mut().expect("store file is always open");
        file.seek(SeekFrom::Start(location.value_offset))?;
        let mut value = vec![0; location.value_len];
        file.read_exact(&mut value)?;
        Ok(Some(value))
    }

    pub fn delete(&mut self, key: impl AsRef<[u8]>) -> Result<bool, StoreError> {
        let key = key.as_ref();
        validate_key(key)?;
        if !self.index.contains_key(key) {
            return Ok(false);
        }

        self.append(Operation::Delete, key, &[])?;
        self.index.remove(key);
        Ok(true)
    }

    /// Rewrites only live records and swaps the compacted log into place.
    ///
    /// The backup-and-rename protocol is recoverable after interruption on both
    /// Unix and Windows. `open` automatically completes or rolls back the swap.
    pub fn compact(&mut self) -> Result<(), StoreError> {
        let mut keys: Vec<Vec<u8>> = self.index.keys().cloned().collect();
        keys.sort();
        let mut live = Vec::with_capacity(keys.len());
        for key in keys {
            let value = self
                .get(&key)?
                .expect("a key in the index always points to a value");
            live.push((key, value));
        }

        let temp_path = sidecar(&self.path, ".compact.tmp");
        let backup_path = sidecar(&self.path, ".compact.bak");
        remove_if_exists(&temp_path)?;
        remove_if_exists(&backup_path)?;

        let mut temp = OpenOptions::new()
            .create_new(true)
            .read(true)
            .write(true)
            .open(&temp_path)?;
        let mut new_index = HashMap::with_capacity(live.len());
        let mut offset = 0_u64;
        for (key, value) in live {
            let encoded = record::encode(Operation::Set, &key, &value);
            let key_len = key.len();
            temp.write_all(&encoded)?;
            new_index.insert(
                key,
                Location {
                    value_offset: offset + HEADER_LEN as u64 + key_len as u64,
                    value_len: value.len(),
                },
            );
            offset += encoded.len() as u64;
        }
        temp.sync_all()?;
        drop(temp);

        if let Some(file) = self.file.take() {
            file.sync_all()?;
            drop(file);
        }

        if self.path.exists() {
            fs::rename(&self.path, &backup_path)?;
        }
        if let Err(error) = fs::rename(&temp_path, &self.path) {
            if backup_path.exists() && !self.path.exists() {
                let _ = fs::rename(&backup_path, &self.path);
            }
            self.file = Some(open_log(&self.path)?);
            return Err(error.into());
        }

        self.file = Some(open_log(&self.path)?);
        self.index = new_index;
        remove_if_exists(&backup_path)?;
        Ok(())
    }

    pub fn stats(&self) -> Result<Stats, StoreError> {
        Ok(Stats {
            live_keys: self.index.len(),
            log_bytes: self
                .file
                .as_ref()
                .expect("store file is always open")
                .metadata()?
                .len(),
        })
    }

    pub fn sync(&self) -> Result<(), StoreError> {
        self.file
            .as_ref()
            .expect("store file is always open")
            .sync_all()?;
        Ok(())
    }

    fn append(
        &mut self,
        operation: Operation,
        key: &[u8],
        value: &[u8],
    ) -> Result<u64, StoreError> {
        let encoded = record::encode(operation, key, value);
        let file = self.file.as_mut().expect("store file is always open");
        let offset = file.metadata()?.len();
        file.seek(SeekFrom::End(0))?;
        file.write_all(&encoded)?;
        file.sync_data()?;
        Ok(offset)
    }
}

fn replay(file: &mut File) -> Result<HashMap<Vec<u8>, Location>, StoreError> {
    let file_len = file.metadata()?.len();
    let mut index = HashMap::new();
    let mut offset = 0_u64;

    while offset < file_len {
        let remaining = file_len - offset;
        if remaining < HEADER_LEN as u64 {
            file.set_len(offset)?;
            break;
        }

        file.seek(SeekFrom::Start(offset))?;
        let mut header_bytes = [0_u8; HEADER_LEN];
        file.read_exact(&mut header_bytes)?;
        let header = record::decode_header(&header_bytes)
            .map_err(|reason| StoreError::Corruption { offset, reason })?;
        let record_len = HEADER_LEN as u64 + header.key_len as u64 + header.value_len as u64;
        if remaining < record_len {
            file.set_len(offset)?;
            break;
        }

        let mut key = vec![0; header.key_len];
        let mut value = vec![0; header.value_len];
        file.read_exact(&mut key)?;
        file.read_exact(&mut value)?;
        if !record::verify(&header, &key, &value) {
            return Err(StoreError::Corruption {
                offset,
                reason: "checksum mismatch",
            });
        }

        match header.operation {
            Operation::Set => {
                index.insert(
                    key,
                    Location {
                        value_offset: offset + HEADER_LEN as u64 + header.key_len as u64,
                        value_len: header.value_len,
                    },
                );
            }
            Operation::Delete => {
                index.remove(&key);
            }
        }
        offset += record_len;
    }

    Ok(index)
}

fn recover_interrupted_compaction(path: &Path) -> Result<(), StoreError> {
    let temp = sidecar(path, ".compact.tmp");
    let backup = sidecar(path, ".compact.bak");

    if path.exists() {
        remove_if_exists(&backup)?;
        remove_if_exists(&temp)?;
    } else if backup.exists() {
        fs::rename(&backup, path)?;
        remove_if_exists(&temp)?;
    } else if temp.exists() {
        fs::rename(&temp, path)?;
    }
    Ok(())
}

fn open_log(path: &Path) -> Result<File, std::io::Error> {
    OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)
}

fn validate_key(key: &[u8]) -> Result<(), StoreError> {
    if key.is_empty() || key.len() > MAX_KEY_LEN {
        Err(StoreError::InvalidKey)
    } else {
        Ok(())
    }
}

fn sidecar(path: &Path, suffix: &str) -> PathBuf {
    let mut name: OsString = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

fn remove_if_exists(path: &Path) -> Result<(), std::io::Error> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}
