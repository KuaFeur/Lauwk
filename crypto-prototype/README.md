# Lauwk cryptographic feasibility prototype

This isolated crate evaluates OpenMLS's draft post-quantum MLS ciphersuites. It is not linked into the Lauwk server, Docker image or web client.

The first test targets `MLS_256_MLKEM1024_AES256GCM_SHA512_MLDSA87` using OpenMLS 0.10.0-rc.1 and the libcrux provider. It verifies a two-member group join and an encrypted application-message round trip.

**Experimental only:** this is an IETF draft ciphersuite on a release-candidate protocol implementation. The OpenMLS audit of earlier releases does not audit this release candidate or this ciphersuite. Passing this test is not a security audit and does not authorize production use.

The production client still needs durable, crash-consistent browser storage for MLS state, secure key lifecycle and deletion, authenticated device identity, key transparency, group membership handling, attachment encryption, recovery and an independent review.
