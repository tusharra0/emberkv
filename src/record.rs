use crc32fast::Hasher;

pub(crate) const MAGIC: [u8; 4] = *b"EKV1";
pub(crate) const HEADER_LEN: usize = 17;
pub(crate) const MAX_KEY_LEN: usize = 1024 * 1024;
pub(crate) const MAX_VALUE_LEN: usize = 64 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub(crate) enum Operation {
    Set = 1,
    Delete = 2,
}

impl TryFrom<u8> for Operation {
    type Error = ();

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            1 => Ok(Self::Set),
            2 => Ok(Self::Delete),
            _ => Err(()),
        }
    }
}

pub(crate) struct Header {
    pub(crate) checksum: u32,
    pub(crate) operation: Operation,
    pub(crate) key_len: usize,
    pub(crate) value_len: usize,
}

pub(crate) fn encode(operation: Operation, key: &[u8], value: &[u8]) -> Vec<u8> {
    let key_len = key.len() as u32;
    let value_len = value.len() as u32;
    let checksum = checksum(operation, key_len, value_len, key, value);

    let mut record = Vec::with_capacity(HEADER_LEN + key.len() + value.len());
    record.extend_from_slice(&MAGIC);
    record.extend_from_slice(&checksum.to_le_bytes());
    record.push(operation as u8);
    record.extend_from_slice(&key_len.to_le_bytes());
    record.extend_from_slice(&value_len.to_le_bytes());
    record.extend_from_slice(key);
    record.extend_from_slice(value);
    record
}

pub(crate) fn decode_header(bytes: &[u8; HEADER_LEN]) -> Result<Header, &'static str> {
    if bytes[..4] != MAGIC {
        return Err("invalid record magic");
    }

    let checksum = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
    let operation = Operation::try_from(bytes[8]).map_err(|_| "invalid operation")?;
    let key_len = u32::from_le_bytes(bytes[9..13].try_into().unwrap()) as usize;
    let value_len = u32::from_le_bytes(bytes[13..17].try_into().unwrap()) as usize;

    if key_len == 0 || key_len > MAX_KEY_LEN {
        return Err("invalid key length");
    }
    if value_len > MAX_VALUE_LEN {
        return Err("invalid value length");
    }
    if operation == Operation::Delete && value_len != 0 {
        return Err("delete record contains a value");
    }

    Ok(Header {
        checksum,
        operation,
        key_len,
        value_len,
    })
}

pub(crate) fn verify(header: &Header, key: &[u8], value: &[u8]) -> bool {
    checksum(
        header.operation,
        header.key_len as u32,
        header.value_len as u32,
        key,
        value,
    ) == header.checksum
}

fn checksum(operation: Operation, key_len: u32, value_len: u32, key: &[u8], value: &[u8]) -> u32 {
    let mut hasher = Hasher::new();
    hasher.update(&[operation as u8]);
    hasher.update(&key_len.to_le_bytes());
    hasher.update(&value_len.to_le_bytes());
    hasher.update(key);
    hasher.update(value);
    hasher.finalize()
}
