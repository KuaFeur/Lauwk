use openmls::prelude::{
    tls_codec::{DeserializeBytes, Serialize, VLBytes},
    BasicCredential, Ciphersuite, CredentialType, CredentialWithKey, Extensions, GroupId, KeyPackage,
    KeyPackageIn, MlsGroup, MlsGroupCreateConfig, MlsGroupJoinConfig, MlsMessageBodyIn,
    MlsMessageIn, ProcessedMessageContent, ProcessedWelcome, ProtocolVersion,
};
use openmls_basic_credential::SignatureKeyPair;
use openmls_libcrux_crypto::Provider;
use openmls_traits::OpenMlsProvider;
use serde::Serialize as SerdeSerialize;
use wasm_bindgen::prelude::*;
use zeroize::Zeroizing;

use crate::snapshot::{export_encrypted_snapshot, restore_encrypted_snapshot};

const PQ_SUITE: Ciphersuite = Ciphersuite::MLS_256_MLKEM1024_AES256GCM_SHA512_MLDSA87;

#[derive(SerdeSerialize)]
struct AddMemberOutput {
    commit: Vec<u8>,
    welcome: Vec<u8>,
}

/// Browser-facing OpenMLS state manager. Private MLS state remains inside the
/// encrypted local snapshot; only public KeyPackages and MLS messages leave it.
#[wasm_bindgen]
pub struct LauwkCryptoState {
    provider: Provider,
    passphrase: Zeroizing<String>,
    context: Vec<u8>,
    signature_public_key: Option<Vec<u8>>,
    identity: Option<Vec<u8>>,
}

#[wasm_bindgen]
impl LauwkCryptoState {
    #[wasm_bindgen(constructor)]
    pub fn new(
        passphrase: String,
        context: Vec<u8>,
        snapshot: Option<Vec<u8>>,
        signature_public_key: Option<Vec<u8>>,
        identity: Option<Vec<u8>>,
    ) -> Result<LauwkCryptoState, JsValue> {
        let provider = Provider::new()
            .map_err(|error| JsValue::from_str(&format!("crypto provider: {error:?}")))?;
        if let Some(snapshot) = snapshot {
            restore_encrypted_snapshot(&provider, &passphrase, &context, &snapshot)
                .map_err(|error| JsValue::from_str(&error.to_string()))?;
        }
        if signature_public_key.is_some() != identity.is_some() {
            return Err(JsValue::from_str("incomplete MLS device identity"));
        }
        Ok(Self {
            provider,
            passphrase: Zeroizing::new(passphrase),
            context,
            signature_public_key,
            identity,
        })
    }

    /// Create a post-quantum ML-DSA-87 identity and one-time ML-KEM-1024 KeyPackage.
    /// Persist export_snapshot() before publishing the returned public KeyPackage.
    pub fn create_key_package(&mut self, identity: Vec<u8>) -> Result<Vec<u8>, JsValue> {
        if identity.is_empty() || identity.len() > 256 {
            return Err(JsValue::from_str("invalid MLS device identity"));
        }
        if let Some(existing_identity) = self.identity.as_ref() {
            if existing_identity != &identity {
                return Err(JsValue::from_str("MLS device identity cannot be changed after initialization"));
            }
        }
        let signer = match self.signature_public_key.as_ref() {
            Some(public) => SignatureKeyPair::read(self.provider.storage(), public, PQ_SUITE.signature_algorithm())
                .ok_or_else(|| JsValue::from_str("MLS signing key is missing from local state"))?,
            None => SignatureKeyPair::new(PQ_SUITE.signature_algorithm())
                .map_err(|error| JsValue::from_str(&format!("signature key: {error:?}")))?,
        };
        signer.store(self.provider.storage())
            .map_err(|error| JsValue::from_str(&format!("store signature key: {error:?}")))?;
        let credential = BasicCredential::new(identity.clone());
        let credential_with_key = CredentialWithKey {
            credential: credential.into(),
            signature_key: signer.public().into(),
        };
        let bundle = KeyPackage::builder()
            .key_package_extensions(Extensions::default())
            .build(PQ_SUITE, &self.provider, &signer, credential_with_key)
            .map_err(|error| JsValue::from_str(&format!("KeyPackage: {error:?}")))?;
        let bytes = bundle.key_package().tls_serialize_detached()
            .map_err(|error| JsValue::from_str(&format!("KeyPackage encoding: {error:?}")))?;
        self.signature_public_key = Some(signer.to_public_vec());
        self.identity = Some(identity);
        Ok(bytes)
    }

    pub fn signature_public_key(&self) -> Result<Vec<u8>, JsValue> {
        self.signature_public_key.clone().ok_or_else(|| JsValue::from_str("MLS device identity is not initialized"))
    }

    pub fn has_group(&self, conversation_id: Vec<u8>) -> Result<bool, JsValue> {
        let group_id = checked_group_id(&conversation_id)?;
        MlsGroup::load(self.provider.storage(), &group_id)
            .map(|group| group.is_some())
            .map_err(|error| JsValue::from_str(&format!("load MLS group: {error:?}")))
    }

    /// Create a group whose ID is the server's 16-byte conversation UUID.
    pub fn create_group(&self, conversation_id: Vec<u8>) -> Result<Vec<u8>, JsValue> {
        let group_id = checked_group_id(&conversation_id)?;
        if MlsGroup::load(self.provider.storage(), &group_id)
            .map_err(|error| JsValue::from_str(&format!("load existing MLS group: {error:?}")))?
            .is_some()
        {
            return Ok(group_id.to_vec());
        }
        let signer = self.signer()?;
        let identity = self.identity.as_ref().ok_or_else(|| JsValue::from_str("MLS identity is not initialized"))?;
        let credential = BasicCredential::new(identity.clone());
        let credential_with_key = CredentialWithKey {
            credential: credential.into(),
            signature_key: signer.public().into(),
        };
        let config = MlsGroupCreateConfig::builder()
            .ciphersuite(PQ_SUITE)
            .use_ratchet_tree_extension(true)
            .build();
        let group = MlsGroup::new_with_group_id(
            &self.provider, &signer, &config, group_id, credential_with_key,
        ).map_err(|error| JsValue::from_str(&format!("create MLS group: {error:?}")))?;
        Ok(group.group_id().to_vec())
    }

    /// Add one validated PQ KeyPackage. The caller must persist the pending snapshot,
    /// deliver commit and welcome, then call merge_pending_commit after server acceptance.
    pub fn add_member(&self, conversation_id: Vec<u8>, key_package_bytes: Vec<u8>, expected_identity: Vec<u8>) -> Result<JsValue, JsValue> {
        let group_id = checked_group_id(&conversation_id)?;
        let key_package_in = KeyPackageIn::tls_deserialize_exact_bytes(&key_package_bytes)
            .map_err(|error| JsValue::from_str(&format!("invalid KeyPackage encoding: {error:?}")))?;
        let key_package = key_package_in.validate(self.provider.crypto(), ProtocolVersion::Mls10)
            .map_err(|error| JsValue::from_str(&format!("invalid PQ KeyPackage: {error:?}")))?;
        if key_package.ciphersuite() != PQ_SUITE {
            return Err(JsValue::from_str("KeyPackage does not use the required post-quantum ciphersuite"));
        }
        let credential = key_package.leaf_node().credential();
        if credential.credential_type() != CredentialType::Basic {
            return Err(JsValue::from_str("Only BasicCredential identities are accepted"));
        }
        let basic_identity = VLBytes::tls_deserialize_exact_bytes(credential.serialized_content())
            .map_err(|error| JsValue::from_str(&format!("invalid BasicCredential identity: {error:?}")))?;
        if basic_identity.as_slice() != expected_identity.as_slice() {
            return Err(JsValue::from_str("KeyPackage identity does not match the account and device being invited"));
        }
        let signer = self.signer()?;
        let mut group = MlsGroup::load(self.provider.storage(), &group_id)
            .map_err(|error| JsValue::from_str(&format!("load MLS group: {error:?}")))?
            .ok_or_else(|| JsValue::from_str("MLS group not found"))?;
        let (commit, welcome, _) = group.add_members(&self.provider, &signer, &[key_package])
            .map_err(|error| JsValue::from_str(&format!("add MLS member: {error:?}")))?;
        let output = AddMemberOutput {
            commit: commit.to_bytes().map_err(|error| JsValue::from_str(&format!("commit encoding: {error:?}")))?,
            welcome: welcome.to_bytes().map_err(|error| JsValue::from_str(&format!("welcome encoding: {error:?}")))?,
        };
        serde_wasm_bindgen::to_value(&output)
            .map_err(|error| JsValue::from_str(&format!("encode MLS result: {error}")))
    }

    /// Remove one MLS device by its authenticated BasicCredential identity.
    /// Persist the pending commit snapshot, deliver the Commit to every remaining member,
    /// then call merge_pending_commit only after the delivery service accepts it.
    pub fn remove_member(&self, conversation_id: Vec<u8>, expected_identity: Vec<u8>) -> Result<Vec<u8>, JsValue> {
        if expected_identity.is_empty() || expected_identity.len() > 256 {
            return Err(JsValue::from_str("invalid MLS member identity"));
        }
        let group_id = checked_group_id(&conversation_id)?;
        let mut group = MlsGroup::load(self.provider.storage(), &group_id)
            .map_err(|error| JsValue::from_str(&format!("load MLS group: {error:?}")))?
            .ok_or_else(|| JsValue::from_str("MLS group not found"))?;
        let own_index = group.own_leaf_index();
        let target_index = group.members().find_map(|member| {
            if member.index == own_index || member.credential.credential_type() != CredentialType::Basic {
                return None;
            }
            let identity = VLBytes::tls_deserialize_exact_bytes(member.credential.serialized_content()).ok()?;
            (identity.as_slice() == expected_identity.as_slice()).then_some(member.index)
        }).ok_or_else(|| JsValue::from_str("MLS member identity was not found in this group"))?;
        let signer = self.signer()?;
        let (commit, _welcome, _group_info) = group.remove_members(&self.provider, &signer, &[target_index])
            .map_err(|error| JsValue::from_str(&format!("remove MLS member: {error:?}")))?;
        commit.to_bytes().map_err(|error| JsValue::from_str(&format!("remove commit encoding: {error:?}")))
    }

    pub fn has_pending_commit(&self, conversation_id: Vec<u8>) -> Result<bool, JsValue> {
        let group_id = checked_group_id(&conversation_id)?;
        let group = MlsGroup::load(self.provider.storage(), &group_id)
            .map_err(|error| JsValue::from_str(&format!("load MLS group: {error:?}")))?
            .ok_or_else(|| JsValue::from_str("MLS group not found"))?;
        Ok(group.pending_commit().is_some())
    }

    /// Discard a locally staged commit only when it has not been delivered.
    pub fn clear_pending_commit(&self, conversation_id: Vec<u8>) -> Result<(), JsValue> {
        let group_id = checked_group_id(&conversation_id)?;
        let mut group = MlsGroup::load(self.provider.storage(), &group_id)
            .map_err(|error| JsValue::from_str(&format!("load MLS group: {error:?}")))?
            .ok_or_else(|| JsValue::from_str("MLS group not found"))?;
        group.clear_pending_commit(self.provider.storage())
            .map_err(|error| JsValue::from_str(&format!("clear pending MLS commit: {error:?}")))?;
        Ok(())
    }

    /// Merge a previously sent add/remove-member commit after the delivery service accepted it.
    pub fn merge_pending_commit(&self, conversation_id: Vec<u8>) -> Result<(), JsValue> {
        let group_id = checked_group_id(&conversation_id)?;
        let mut group = MlsGroup::load(self.provider.storage(), &group_id)
            .map_err(|error| JsValue::from_str(&format!("load MLS group: {error:?}")))?
            .ok_or_else(|| JsValue::from_str("MLS group not found"))?;
        group.merge_pending_commit(&self.provider)
            .map_err(|error| JsValue::from_str(&format!("merge MLS commit: {error:?}")))
    }

    /// Join a conversation from its MLS Welcome. Persist a fresh snapshot before acknowledging it.
    pub fn process_welcome(&self, welcome_bytes: Vec<u8>) -> Result<Vec<u8>, JsValue> {
        let incoming = MlsMessageIn::tls_deserialize_exact_bytes(&welcome_bytes)
            .map_err(|error| JsValue::from_str(&format!("invalid Welcome encoding: {error:?}")))?;
        let welcome = match incoming.extract() {
            MlsMessageBodyIn::Welcome(welcome) => welcome,
            _ => return Err(JsValue::from_str("message is not an MLS Welcome")),
        };
        let config = MlsGroupJoinConfig::builder().use_ratchet_tree_extension(true).build();
        let processed = ProcessedWelcome::new_from_welcome(&self.provider, &config, welcome)
            .map_err(|error| JsValue::from_str(&format!("process MLS Welcome: {error:?}")))?;
        let staged = processed.into_staged_welcome(&self.provider, None)
            .map_err(|error| JsValue::from_str(&format!("stage MLS Welcome: {error:?}")))?;
        let group = staged.into_group(&self.provider)
            .map_err(|error| JsValue::from_str(&format!("join MLS group: {error:?}")))?;
        Ok(group.group_id().to_vec())
    }

    /// Encrypt an application payload. Persist export_snapshot() before sending the returned bytes.
    pub fn encrypt_message(&self, conversation_id: Vec<u8>, plaintext: Vec<u8>) -> Result<Vec<u8>, JsValue> {
        if plaintext.is_empty() || plaintext.len() > 1024 * 1024 {
            return Err(JsValue::from_str("MLS message size is invalid"));
        }
        let group_id = checked_group_id(&conversation_id)?;
        let signer = self.signer()?;
        let mut group = MlsGroup::load(self.provider.storage(), &group_id)
            .map_err(|error| JsValue::from_str(&format!("load MLS group: {error:?}")))?
            .ok_or_else(|| JsValue::from_str("MLS group not found"))?;
        let message = group.create_message(&self.provider, &signer, &plaintext)
            .map_err(|error| JsValue::from_str(&format!("encrypt MLS message: {error:?}")))?;
        message.to_bytes().map_err(|error| JsValue::from_str(&format!("serialize MLS message: {error:?}")))
    }

    /// Authenticate and process a received MLS message. Empty output means a commit/proposal,
    /// not an application payload. Persist a new snapshot before acknowledging the server message.
    pub async fn process_message(&self, conversation_id: Vec<u8>, message_bytes: Vec<u8>) -> Result<Vec<u8>, JsValue> {
        let group_id = checked_group_id(&conversation_id)?;
        let mut group = MlsGroup::load(self.provider.storage(), &group_id)
            .map_err(|error| JsValue::from_str(&format!("load MLS group: {error:?}")))?
            .ok_or_else(|| JsValue::from_str("MLS group not found"))?;
        let incoming = MlsMessageIn::tls_deserialize_exact_bytes(&message_bytes)
            .map_err(|error| JsValue::from_str(&format!("invalid MLS message: {error:?}")))?;
        let protocol_message = incoming.try_into_protocol_message()
            .map_err(|error| JsValue::from_str(&format!("invalid MLS protocol message: {error:?}")))?;
        let processed = group.process_message(&self.provider, protocol_message)
            .map_err(|error| JsValue::from_str(&format!("authenticate MLS message: {error:?}")))?;
        match processed.into_content() {
            ProcessedMessageContent::ApplicationMessage(message) => Ok(message.into_bytes()),
            ProcessedMessageContent::StagedCommitMessage(commit) => {
                group.merge_staged_commit(&self.provider, *commit)
                    .map_err(|error| JsValue::from_str(&format!("merge received MLS commit: {error:?}")))?;
                Ok(Vec::new())
            }
            ProcessedMessageContent::ProposalMessage(proposal) => {
                group.store_pending_proposal(self.provider.storage(), *proposal)
                    .map_err(|error| JsValue::from_str(&format!("store MLS proposal: {error:?}")))?;
                Ok(Vec::new())
            }
            _ => Err(JsValue::from_str("unsupported MLS message content")),
        }
    }

    pub fn export_snapshot(&self) -> Result<Vec<u8>, JsValue> {
        export_encrypted_snapshot(&self.provider, &self.passphrase, &self.context)
            .map_err(|error| JsValue::from_str(&error.to_string()))
    }

    pub fn snapshot_version(&self) -> u8 { 1 }

    fn signer(&self) -> Result<SignatureKeyPair, JsValue> {
        let public = self.signature_public_key.as_ref()
            .ok_or_else(|| JsValue::from_str("MLS identity is not initialized"))?;
        SignatureKeyPair::read(self.provider.storage(), public, PQ_SUITE.signature_algorithm())
            .ok_or_else(|| JsValue::from_str("MLS signing key is missing from local state"))
    }
}

fn checked_group_id(bytes: &[u8]) -> Result<GroupId, JsValue> {
    if bytes.len() != 16 {
        return Err(JsValue::from_str("conversation ID must be exactly 16 bytes"));
    }
    Ok(GroupId::from_slice(bytes))
}
