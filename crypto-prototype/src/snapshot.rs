//! Password-encrypted persistence snapshots for the in-memory OpenMLS store.
//!
//! The browser client can save these opaque bytes in IndexedDB. Never persist the
//! raw MemoryStorage map or its private key material in browser storage.

use std::collections::HashMap;

use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::{
    aead::{Aead, Payload},
    KeyInit, XChaCha20Poly1305, XNonce,
};
use openmls_libcrux_crypto::Provider;
use openmls_traits::OpenMlsProvider;
use rand_core::{OsRng, RngCore};
use zeroize::Zeroizing;

const MAGIC: &[u8; 4] = b"LWKS";
const FORMAT_VERSION: u8 = 1;
const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 24;
const KEY_LEN: usize = 32;
const HEADER_LEN: usize = 4 + 1 + SALT_LEN + NONCE_LEN;
const MIN_PASSPHRASE_BYTES: usize = 16;
const MAX_PASSPHRASE_BYTES: usize = 1024;
const MAX_CONTEXT_BYTES: usize = 256;
const MAX_SNAPSHOT_BYTES: usize = 64 * 1024 * 1024;
const MAX_ENTRIES: usize = 1_000_000;
const AAD: &[u8] = b"Lauwk MLS local state snapshot v1";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapshotError {
    InvalidFormat,
    TooLarge,
    InvalidPassphrase,
    InvalidContext,
    KeyDerivation,
    Authentication,
    Serialization,
    StorageUnavailable,
}

impl std::fmt::Display for SnapshotError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::InvalidFormat => "invalid Lauwk state snapshot format",
            Self::TooLarge => "Lauwk state snapshot exceeds the size limit",
            Self::InvalidPassphrase => "invalid local state passphrase",
            Self::InvalidContext => "invalid account/device snapshot context",
            Self::KeyDerivation => "could not derive local state encryption key",
            Self::Authentication => "snapshot authentication failed",
            Self::Serialization => "could not serialize local MLS state",
            Self::StorageUnavailable => "MLS storage lock is unavailable",
        })
    }
}

impl std::error::Error for SnapshotError {}

/// Serialize the current MLS store and encrypt it with a password-derived key.
///
/// Parameters are Argon2id v=19, m=64 MiB, t=3, p=1. A separate local unlock passphrase of at least 16 bytes is required; do not silently reuse the account password. The returned bytes are
/// suitable for persistence in IndexedDB; they contain no plaintext MLS state.
pub fn export_encrypted_snapshot(
    provider: &Provider,
    passphrase: &str,
    context: &[u8],
) -> Result<Vec<u8>, SnapshotError> {
    validate_passphrase(passphrase)?;
    validate_context(context)?;
    let values = provider
        .storage()
        .values
        .read()
        .map_err(|_| SnapshotError::StorageUnavailable)?;
    let plaintext = Zeroizing::new(encode_store(&values)?);
    drop(values);

    let mut salt = [0_u8; SALT_LEN];
    let mut nonce = [0_u8; NONCE_LEN];
    OsRng.fill_bytes(&mut salt);
    OsRng.fill_bytes(&mut nonce);

    let key = derive_key(passphrase, &salt)?;
    let cipher = XChaCha20Poly1305::new_from_slice(&key[..])
        .map_err(|_| SnapshotError::KeyDerivation)?;
    let ciphertext = cipher
        .encrypt(
            XNonce::from_slice(&nonce),
            Payload {
                msg: &plaintext,
                aad: &associated_data(context),
            },
        )
        .map_err(|_| SnapshotError::Authentication)?;

    let total = HEADER_LEN
        .checked_add(ciphertext.len())
        .ok_or(SnapshotError::TooLarge)?;
    if total > MAX_SNAPSHOT_BYTES {
        return Err(SnapshotError::TooLarge);
    }

    let mut output = Vec::with_capacity(total);
    output.extend_from_slice(MAGIC);
    output.push(FORMAT_VERSION);
    output.extend_from_slice(&salt);
    output.extend_from_slice(&nonce);
    output.extend_from_slice(&ciphertext);
    Ok(output)
}

/// Authenticate and restore an encrypted snapshot into a fresh OpenMLS provider.
///
/// The caller must persist a newly exported snapshot before sending an outbound
/// MLS message or acknowledging an inbound state-changing message.
pub fn restore_encrypted_snapshot(
    provider: &Provider,
    passphrase: &str,
    context: &[u8],
    snapshot: &[u8],
) -> Result<(), SnapshotError> {
    validate_passphrase(passphrase)?;
    validate_context(context)?;
    if snapshot.len() < HEADER_LEN + 16 || snapshot.len() > MAX_SNAPSHOT_BYTES {
        return Err(SnapshotError::InvalidFormat);
    }
    if &snapshot[..4] != MAGIC || snapshot[4] != FORMAT_VERSION {
        return Err(SnapshotError::InvalidFormat);
    }

    let salt = &snapshot[5..5 + SALT_LEN];
    let nonce = &snapshot[5 + SALT_LEN..HEADER_LEN];
    let ciphertext = &snapshot[HEADER_LEN..];

    let key = derive_key(passphrase, salt)?;
    let cipher = XChaCha20Poly1305::new_from_slice(&key[..])
        .map_err(|_| SnapshotError::KeyDerivation)?;
    let plaintext = Zeroizing::new(
        cipher
            .decrypt(
                XNonce::from_slice(nonce),
                Payload {
                    msg: ciphertext,
                    aad: &associated_data(context),
                },
            )
            .map_err(|_| SnapshotError::Authentication)?,
    );
    let values = decode_store(&plaintext)?;

    let mut storage = provider
        .storage()
        .values
        .write()
        .map_err(|_| SnapshotError::StorageUnavailable)?;
    *storage = values;
    Ok(())
}

fn validate_passphrase(passphrase: &str) -> Result<(), SnapshotError> {
    if passphrase.len() < MIN_PASSPHRASE_BYTES || passphrase.len() > MAX_PASSPHRASE_BYTES {
        return Err(SnapshotError::InvalidPassphrase);
    }
    Ok(())
}

fn validate_context(context: &[u8]) -> Result<(), SnapshotError> {
    if context.is_empty() || context.len() > MAX_CONTEXT_BYTES {
        return Err(SnapshotError::InvalidContext);
    }
    Ok(())
}

fn associated_data(context: &[u8]) -> Vec<u8> {
    let mut aad = Vec::with_capacity(AAD.len() + 4 + context.len());
    aad.extend_from_slice(AAD);
    aad.extend_from_slice(&(context.len() as u32).to_be_bytes());
    aad.extend_from_slice(context);
    aad
}

fn derive_key(passphrase: &str, salt: &[u8]) -> Result<Zeroizing<[u8; KEY_LEN]>, SnapshotError> {
    let params = Params::new(65_536, 3, 1, Some(KEY_LEN)).map_err(|_| SnapshotError::KeyDerivation)?;
    let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut key = Zeroizing::new([0_u8; KEY_LEN]);
    argon2
        .hash_password_into(passphrase.as_bytes(), salt, &mut key[..])
        .map_err(|_| SnapshotError::KeyDerivation)?;
    Ok(key)
}

fn encode_store(
    values: &HashMap<Vec<u8>, Vec<u8>>,
) -> Result<Vec<u8>, SnapshotError> {
    if values.len() > MAX_ENTRIES {
        return Err(SnapshotError::TooLarge);
    }
    let mut output = Vec::new();
    output.extend_from_slice(
        &u32::try_from(values.len())
            .map_err(|_| SnapshotError::TooLarge)?
            .to_be_bytes(),
    );
    for (key, value) in values {
        let key_len = u32::try_from(key.len()).map_err(|_| SnapshotError::TooLarge)?;
        let value_len = u32::try_from(value.len()).map_err(|_| SnapshotError::TooLarge)?;
        output.extend_from_slice(&key_len.to_be_bytes());
        output.extend_from_slice(&value_len.to_be_bytes());
        output.extend_from_slice(key);
        output.extend_from_slice(value);
        if output.len() > MAX_SNAPSHOT_BYTES {
            return Err(SnapshotError::TooLarge);
        }
    }
    Ok(output)
}

fn decode_store(bytes: &[u8]) -> Result<HashMap<Vec<u8>, Vec<u8>>, SnapshotError> {
    if bytes.len() > MAX_SNAPSHOT_BYTES || bytes.len() < 4 {
        return Err(SnapshotError::InvalidFormat);
    }
    let count = u32::from_be_bytes(bytes[..4].try_into().map_err(|_| SnapshotError::InvalidFormat)?)
        as usize;
    if count > MAX_ENTRIES {
        return Err(SnapshotError::TooLarge);
    }

    let mut cursor = 4_usize;
    let mut values = HashMap::with_capacity(count);
    for _ in 0..count {
        let key_len = read_u32(bytes, &mut cursor)? as usize;
        let value_len = read_u32(bytes, &mut cursor)? as usize;
        let key = read_slice(bytes, &mut cursor, key_len)?.to_vec();
        let value = read_slice(bytes, &mut cursor, value_len)?.to_vec();
        if values.insert(key, value).is_some() {
            return Err(SnapshotError::InvalidFormat);
        }
    }
    if cursor != bytes.len() {
        return Err(SnapshotError::InvalidFormat);
    }
    Ok(values)
}

fn read_u32(bytes: &[u8], cursor: &mut usize) -> Result<u32, SnapshotError> {
    let slice = read_slice(bytes, cursor, 4)?;
    Ok(u32::from_be_bytes(
        slice.try_into().map_err(|_| SnapshotError::InvalidFormat)?,
    ))
}

fn read_slice<'a>(
    bytes: &'a [u8],
    cursor: &mut usize,
    length: usize,
) -> Result<&'a [u8], SnapshotError> {
    let end = cursor
        .checked_add(length)
        .ok_or(SnapshotError::InvalidFormat)?;
    let value = bytes.get(*cursor..end).ok_or(SnapshotError::InvalidFormat)?;
    *cursor = end;
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use openmls_traits::OpenMlsProvider;

    #[test]
    fn encrypted_snapshot_round_trips_and_rejects_wrong_password() {
        let original = Provider::new().expect("create original provider");
        original
            .storage()
            .values
            .write()
            .expect("lock original storage")
            .insert(b"test-private-key".to_vec(), b"secret-value".to_vec());

        let snapshot =
            export_encrypted_snapshot(&original, "local-unlock-passphrase", b"account-uuid/device-uuid").expect("export state");
        assert_eq!(&snapshot[..4], MAGIC);
        assert!(!snapshot
            .windows(b"secret-value".len())
            .any(|window| window == b"secret-value"));

        let restored = Provider::new().expect("create restored provider");
        restore_encrypted_snapshot(&restored, "local-unlock-passphrase", b"account-uuid/device-uuid", &snapshot)
            .expect("restore state");
        assert_eq!(
            restored
                .storage()
                .values
                .read()
                .expect("lock restored storage")
                .get(b"test-private-key".as_slice())
                .map(Vec::as_slice),
            Some(b"secret-value".as_slice())
        );

        let wrong_password_provider = Provider::new().expect("create wrong-password provider");
        assert_eq!(
            restore_encrypted_snapshot(&wrong_password_provider, "wrong-local-unlock-passphrase", b"account-uuid/device-uuid", &snapshot),
            Err(SnapshotError::Authentication)
        );
        let wrong_context_provider = Provider::new().expect("create wrong-context provider");
        assert_eq!(
            restore_encrypted_snapshot(
                &wrong_context_provider,
                "local-unlock-passphrase",
                b"another-account/another-device",
                &snapshot
            ),
            Err(SnapshotError::Authentication)
        );
    }

    #[test]
    fn encrypted_snapshot_rejects_tampering_and_bad_headers() {
        let provider = Provider::new().expect("create provider");
        let snapshot = export_encrypted_snapshot(&provider, "local-unlock-passphrase", b"account-uuid/device-uuid")
            .expect("export empty state");
        let restored = Provider::new().expect("create restored provider");

        let mut tampered = snapshot.clone();
        let last = tampered.len() - 1;
        tampered[last] ^= 0x80;
        assert_eq!(
            restore_encrypted_snapshot(&restored, "local-unlock-passphrase", b"account-uuid/device-uuid", &tampered),
            Err(SnapshotError::Authentication)
        );

        assert_eq!(
            restore_encrypted_snapshot(&restored, "local-unlock-passphrase", b"account-uuid/device-uuid", b"bad"),
            Err(SnapshotError::InvalidFormat)
        );
    }
}
