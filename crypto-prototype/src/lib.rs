//! Browser-facing WebAssembly runtime and native feasibility tests for the draft
//! post-quantum MLS ciphersuite. The server never handles private MLS state.

pub mod snapshot;

#[cfg(target_arch = "wasm32")]
pub mod wasm;

#[cfg(test)]
mod tests {
    use openmls::{
        prelude::{
            tls_codec::Deserialize,
            BasicCredential, Ciphersuite, CredentialWithKey, Extensions, KeyPackage,
            MlsGroup, MlsGroupCreateConfig, MlsGroupJoinConfig, MlsMessageBodyIn, MlsMessageIn,
            ProcessedMessageContent, ProcessedWelcome, ProtocolMessage,
        },
    };
    use openmls_basic_credential::SignatureKeyPair;
    use openmls_libcrux_crypto::Provider;
    use openmls_traits::{crypto::OpenMlsCrypto, OpenMlsProvider};

    fn credential(
        identity: &[u8],
        suite: Ciphersuite,
        provider: &Provider,
    ) -> (CredentialWithKey, SignatureKeyPair) {
        let credential = BasicCredential::new(identity.to_vec());
        let signer = SignatureKeyPair::new(suite.signature_algorithm())
            .expect("generate post-quantum signature key");
        signer.store(provider.storage()).expect("persist signer");
        (
            CredentialWithKey {
                credential: credential.into(),
                signature_key: signer.to_public_vec().into(),
            },
            signer,
        )
    }

    #[test]
    fn mlkem1024_mldsa87_two_member_group_roundtrip() {
        let suite = Ciphersuite::MLS_256_MLKEM1024_AES256GCM_SHA512_MLDSA87;
        let alice_provider = Provider::new().expect("create Alice libcrux provider");
        let bob_provider = Provider::new().expect("create Bob libcrux provider");
        assert!(
            alice_provider.crypto().supports(suite).is_ok(),
            "the selected provider must support the pure-PQ suite"
        );

        let (alice_credential, alice_signer) =
            credential(b"alice-device", suite, &alice_provider);
        let (bob_credential, bob_signer) =
            credential(b"bob-device", suite, &bob_provider);

        let bob_key_package = KeyPackage::builder()
            .key_package_extensions(Extensions::default())
            .build(
                suite,
                &bob_provider,
                &bob_signer,
                bob_credential,
            )
            .expect("build Bob post-quantum key package");

        let create_config = MlsGroupCreateConfig::builder()
            .ciphersuite(suite)
            .use_ratchet_tree_extension(true)
            .build();
        let mut alice_group = MlsGroup::new(
            &alice_provider,
            &alice_signer,
            &create_config,
            alice_credential,
        )
        .expect("create Alice MLS group");

        let (add_commit, welcome, _group_info) = alice_group
            .add_members(
                &alice_provider,
                &alice_signer,
                std::slice::from_ref(bob_key_package.key_package()),
            )
            .expect("add Bob to the group");
        let _ = add_commit;
        alice_group
            .merge_pending_commit(&alice_provider)
            .expect("merge Alice's add-member commit");
        let ratchet_tree = alice_group.export_ratchet_tree().into();

        let welcome = match MlsMessageIn::tls_deserialize_exact(
            welcome.to_bytes().expect("serialize Welcome"),
        )
        .expect("deserialize Welcome")
        .extract()
        {
            MlsMessageBodyIn::Welcome(welcome) => welcome,
            _ => panic!("expected Welcome message"),
        };

        let join_config = MlsGroupJoinConfig::builder()
            .use_ratchet_tree_extension(true)
            .build();
        let processed_welcome = ProcessedWelcome::new_from_welcome(
            &bob_provider,
            &join_config,
            welcome,
        )
        .expect("process Bob's Welcome");
        let staged = processed_welcome
            .into_staged_welcome(&bob_provider, Some(ratchet_tree))
            .expect("stage Bob's group join");
        let mut bob_group = staged
            .into_group(&bob_provider)
            .expect("create Bob's group state");

        assert_eq!(alice_group.members().count(), 2);
        assert_eq!(bob_group.members().count(), 2);
        assert_eq!(
            alice_group.epoch_authenticator().as_slice(),
            bob_group.epoch_authenticator().as_slice()
        );

        let plaintext = b"Lauwk PQ MLS application message";
        let outbound = alice_group
            .create_message(&alice_provider, &alice_signer, plaintext)
            .expect("encrypt MLS application message");
        let inbound = MlsMessageIn::tls_deserialize_exact(
            outbound.to_bytes().expect("serialize MLS message"),
        )
        .expect("deserialize MLS message");
        let protocol_message: ProtocolMessage = inbound
            .try_into_protocol_message()
            .expect("application protocol message");
        let processed = bob_group
            .process_message(&bob_provider, protocol_message)
            .expect("authenticate and decrypt MLS message");

        match processed.into_content() {
            ProcessedMessageContent::ApplicationMessage(message) => {
                assert_eq!(message.into_bytes(), plaintext);
            }
            other => panic!("expected application message, got {other:?}"),
        }

        let bob_index = bob_group.own_leaf_index();
        let (remove_commit, _welcome, _group_info) = alice_group
            .remove_members(&alice_provider, &alice_signer, &[bob_index])
            .expect("remove Bob and rotate the MLS epoch");
        let remove_bytes = remove_commit.to_bytes().expect("serialize removal commit");
        alice_group
            .merge_pending_commit(&alice_provider)
            .expect("merge removal commit on Alice");

        let incoming = MlsMessageIn::tls_deserialize_exact(remove_bytes)
            .expect("deserialize removal commit");
        let protocol_message = incoming
            .try_into_protocol_message()
            .expect("removal protocol message");
        let processed = bob_group
            .process_message(&bob_provider, protocol_message)
            .expect("authenticate removal commit");
        match processed.into_content() {
            ProcessedMessageContent::StagedCommitMessage(commit) => {
                bob_group
                    .merge_staged_commit(&bob_provider, *commit)
                    .expect("merge removal commit on Bob");
            }
            other => panic!("expected removal commit, got {other:?}"),
        }
        assert!(!bob_group.is_active(), "removed Bob must become inactive");

        let future = alice_group
            .create_message(&alice_provider, &alice_signer, b"post-removal secret")
            .expect("encrypt in the new MLS epoch");
        let incoming = MlsMessageIn::tls_deserialize_exact(
            future.to_bytes().expect("serialize post-removal message"),
        )
        .expect("deserialize post-removal message");
        let protocol_message = incoming
            .try_into_protocol_message()
            .expect("post-removal application protocol message");
        assert!(
            bob_group.process_message(&bob_provider, protocol_message).is_err(),
            "a removed member must not decrypt messages from the new epoch"
        );
    }
}
