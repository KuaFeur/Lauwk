use argon2::password_hash::rand_core::OsRng as PasswordHashOsRng;
use openmls_libcrux_crypto::Provider;
use wasm_bindgen::prelude::*;
use zeroize::Zeroizing;

use crate::snapshot::{export_encrypted_snapshot, restore_encrypted_snapshot};

/// Browser-facing holder for the OpenMLS provider.
///
/// The browser stores only the encrypted snapshot returned by
/// `export_snapshot` in IndexedDB. Never persist the in-memory provider itself.
#[wasm_bindgen]
pub struct LauwkCryptoState {
    provider: Provider,
    passphrase: Zeroizing<String>,
    context: Vec<u8>,
}

#[wasm_bindgen]
impl LauwkCryptoState {
    /// Create a new client state or restore one from an encrypted snapshot.
    #[wasm_bindgen(constructor)]
    pub fn new(
        passphrase: String,
        context: Vec<u8>,
        snapshot: Option<Vec<u8>>,
    ) -> Result<LauwkCryptoState, JsValue> {
        let provider = Provider::new()
            .map_err(|error| JsValue::from_str(&format!("crypto provider: {error:?}")))?;
        if let Some(snapshot) = snapshot {
            restore_encrypted_snapshot(&provider, &passphrase, &context, &snapshot)
                .map_err(|error| JsValue::from_str(&error.to_string()))?;
        }
        Ok(Self {
            provider,
            passphrase: Zeroizing::new(passphrase),
            context,
        })
    }

    /// Export the current local MLS state as authenticated ciphertext.
    pub fn export_snapshot(&self) -> Result<Vec<u8>, JsValue> {
        export_encrypted_snapshot(&self.provider, &self.passphrase, &self.context)
            .map_err(|error| JsValue::from_str(&error.to_string()))
    }

    /// Return the snapshot format version for client-side migration handling.
    pub fn snapshot_version(&self) -> u8 {
        1
    }
}
