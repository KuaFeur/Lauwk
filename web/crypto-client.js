import init, { LauwkCryptoState } from "./crypto-pkg/lauwk_crypto_prototype.js";
import {
  loadDeviceCryptoState,
  saveEncryptedSnapshot,
  getOrCreateDevicePassphrase,
  setDevicePassphrase,
  createLocalMessageVault,
} from "./crypto-storage.js";

let wasmReady;

const ENVELOPE_MAGIC = new Uint8Array([0x4c, 0x57, 0x4b, 0x31]);
const ENVELOPE_TYPES = Object.freeze({ application: 1, commit: 2, welcome: 3, metadata: 4, reaction: 5 });

function wrapEnvelope(kind, payload) {
  const type = ENVELOPE_TYPES[kind];
  if (!type) throw new TypeError("Unknown MLS envelope type.");
  const bytes = payload instanceof Uint8Array ? payload : new Uint8Array(payload);
  const output = new Uint8Array(ENVELOPE_MAGIC.length + 1 + bytes.length);
  output.set(ENVELOPE_MAGIC, 0);
  output[4] = type;
  output.set(bytes, 5);
  return output;
}

function unwrapEnvelope(encoded) {
  const bytes = typeof encoded === "string" ? decodeBase64Url(encoded) : new Uint8Array(encoded);
  if (bytes.length < 6 || !ENVELOPE_MAGIC.every((byte, index) => bytes[index] === byte)) {
    throw new Error("Format d’enveloppe Lauwk inconnu.");
  }
  const kind = Object.keys(ENVELOPE_TYPES).find(key => ENVELOPE_TYPES[key] === bytes[4]);
  if (!kind) throw new Error("Type d’enveloppe Lauwk inconnu.");
  return { kind, payload: bytes.slice(5) };
}

function decodeBase64Url(value) {
  const base64 = value.replace(/-/g, "+").replace(/_/g, "/");
  const padded = base64 + "=".repeat((4 - base64.length % 4) % 4);
  const binary = atob(padded);
  return Uint8Array.from(binary, char => char.charCodeAt(0));
}

function uuidBytes(value) {
  const hex = String(value).replaceAll("-", "");
  if (!/^[0-9a-f]{32}$/i.test(hex)) throw new TypeError("Invalid UUID.");
  return Uint8Array.from(hex.match(/.{2}/g), part => parseInt(part, 16));
}

function base64UrlEncode(value) {
  const bytes = value instanceof Uint8Array ? value : new Uint8Array(value);
  let binary = "";
  for (const byte of bytes) binary += String.fromCharCode(byte);
  return btoa(binary).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/g, "");
}

function createDeviceId() {
  if (!crypto.randomUUID) throw new Error("Ce navigateur ne permet pas de créer un identifiant d’appareil sécurisé.");
  return crypto.randomUUID();
}

async function registerDevice(request, state, accountId, deviceId, identity) {
  const keyPackage = state.create_key_package(identity);
  const signaturePublicKey = state.signature_public_key();
  const snapshot = state.export_snapshot();
  await saveEncryptedSnapshot(accountId, deviceId, snapshot, signaturePublicKey, identity, {});
  await request("/api/devices", {
    method: "POST",
    body: JSON.stringify({
      id: deviceId,
      label: navigator.userAgent.includes("iPhone") ? "iPhone" : "Navigateur",
      protocol_version: 1,
      bundle: base64UrlEncode(keyPackage),
    }),
  });
  return { signaturePublicKey, identity };
}

export async function initializeCrypto(accountId, request) {
  if (!accountId) throw new Error("Compte Lauwk introuvable.");
  wasmReady ??= init();
  await wasmReady;

  const storageKey = "lauwk-device-" + accountId;
  let deviceId = localStorage.getItem(storageKey);
  if (!deviceId) {
    deviceId = createDeviceId();
    localStorage.setItem(storageKey, deviceId);
  }
  const localState = await loadDeviceCryptoState(accountId, deviceId);
  let passphrase = await getOrCreateDevicePassphrase(accountId, deviceId);

  if (localState?.snapshot) {
    const context = new TextEncoder().encode(accountId + "/" + deviceId);
    let state;
    try {
      state = new LauwkCryptoState(
        passphrase,
        context,
        localState.snapshot,
        localState.signaturePublicKey,
        localState.identity,
      );
    } catch (restoreError) {
      // One-time compatibility path for snapshots created by the previous
      // user-entered passphrase flow. New devices never show this prompt.
      const legacyPassphrase = window.prompt(
        "Une ancienne sauvegarde chiffrée a été trouvée sur cet appareil. Saisissez une dernière fois son ancienne phrase secrète pour la migrer.",
      );
      if (legacyPassphrase == null) throw new Error("Migration de l’ancienne sauvegarde annulée.");
      state = new LauwkCryptoState(
        legacyPassphrase,
        context,
        localState.snapshot,
        localState.signaturePublicKey,
        localState.identity,
      );
      passphrase = legacyPassphrase;
      await setDevicePassphrase(accountId, deviceId, legacyPassphrase);
    }
    try {
      await request("/api/devices/" + encodeURIComponent(deviceId) + "/bind", {
        method: "POST",
        body: JSON.stringify({}),
      });
    } catch (error) {
      if (error.status === 404) {
        // The local snapshot can outlive its server-side device record (for example,
        // when an earlier first-time registration was interrupted). Never reuse that
        // orphaned identity: enrol a fresh device automatically after this authenticated login.
        const replacementDeviceId = createDeviceId();
        localStorage.setItem(storageKey, replacementDeviceId);
        return initializeCrypto(accountId, request);
      }
      throw error;
    }
    const identity = localState.identity;
    const signaturePublicKey = localState.signaturePublicKey;
    const client = createCryptoFacade({ state, accountId, deviceId, identity, signaturePublicKey, request, passphrase, processedMessages: localState.processedMessages });
    // Refresh the public MLS KeyPackage on every restored-device startup.
    // Older installs may have a missing or expired server-side validity window.
    await client.refreshKeyPackage();
    return client;
  }

  const identity = new TextEncoder().encode(accountId + ":" + deviceId);
  const context = new TextEncoder().encode(accountId + "/" + deviceId);
  const state = new LauwkCryptoState(passphrase, context, null, null, null);
  const keys = await registerDevice(request, state, accountId, deviceId, identity);
  return createCryptoFacade({ state, accountId, deviceId, ...keys, request, passphrase, processedMessages: {} });
}

function createCryptoFacade({ state, accountId, deviceId, identity, signaturePublicKey, request, passphrase, processedMessages = {} }) {
  const vaultPromise = createLocalMessageVault(accountId, deviceId, passphrase);
  const processed = structuredClone(processedMessages || {});
  async function persist() {
    const snapshot = state.export_snapshot();
    await saveEncryptedSnapshot(accountId, deviceId, snapshot, signaturePublicKey, identity, processed);
  }

  // OpenMLS state and its IndexedDB snapshot form one mutable state machine.
  // Serialize all access so message polling cannot race an invitation or key rotation.
  let stateOperations = Promise.resolve();
  function runStateOperation(operation) {
    const result = stateOperations.then(operation, operation);
    stateOperations = result.then(() => undefined, () => undefined);
    return result;
  }

  return {
    deviceId,
    isProcessed(conversationId, messageKey) {
      return (processed[conversationId] || []).includes(messageKey);
    },
    async markProcessed(conversationId, messageKey) {
      return runStateOperation(async () => {
        const entries = processed[conversationId] || (processed[conversationId] = []);
        if (!entries.includes(messageKey)) entries.push(messageKey);
        if (entries.length > 5000) entries.splice(0, entries.length - 5000);
        await persist();
      });
    },
    hasGroup(conversationId) {
      return runStateOperation(() => state.has_group(uuidBytes(conversationId)));
    },
    async createGroup(conversationId) {
      return runStateOperation(async () => {
        const result = state.create_group(uuidBytes(conversationId));
        await persist();
        return result;
      });
    },
    async addMember(conversationId, keyPackage, expectedIdentity) {
      return runStateOperation(async () => {
        const result = state.add_member(uuidBytes(conversationId), keyPackage, new Uint8Array(expectedIdentity));
        await persist();
        return {
          alreadyMember: Boolean(result.already_member),
          commit: new Uint8Array(result.commit || []),
          welcome: new Uint8Array(result.welcome || []),
        };
      });
    },
    async removeMember(conversationId, expectedIdentity) {
      return runStateOperation(async () => {
        const commit = state.remove_member(
          uuidBytes(conversationId),
          new TextEncoder().encode(expectedIdentity),
        );
        await persist();
        return new Uint8Array(commit);
      });
    },
    async mergePendingCommit(conversationId) {
      return runStateOperation(async () => {
        state.merge_pending_commit(uuidBytes(conversationId));
        await persist();
      });
    },
    async processWelcome(welcome, conversationId, messageKey) {
      return runStateOperation(async () => {
        const groupId = new Uint8Array(state.process_welcome(new Uint8Array(welcome)));
        if (conversationId && messageKey) {
          const entries = processed[conversationId] || (processed[conversationId] = []);
          if (!entries.includes(messageKey)) entries.push(messageKey);
        }
        await persist();
        return groupId;
      });
    },
    async encryptMessage(conversationId, plaintext, messageId) {
      return runStateOperation(async () => {
        const encrypted = state.encrypt_message(uuidBytes(conversationId), new Uint8Array(plaintext));
        await (await vaultPromise).save(messageId, new TextDecoder().decode(plaintext));
        await persist();
        return new Uint8Array(encrypted);
      });
    },
    async processMessage(conversationId, envelope, messageId, messageKey) {
      return runStateOperation(async () => {
        const plaintext = await state.process_message(uuidBytes(conversationId), new Uint8Array(envelope));
        const bytes = new Uint8Array(plaintext);
        if (bytes.length && messageId) await (await vaultPromise).save(messageId, new TextDecoder().decode(bytes));
        if (messageKey) {
          const entries = processed[conversationId] || (processed[conversationId] = []);
          if (!entries.includes(messageKey)) entries.push(messageKey);
        }
        await persist();
        return bytes;
      });
    },
    async saveLocalMessage(messageId, plaintext) {
      await (await vaultPromise).save(messageId, plaintext);
    },
    async loadLocalMessage(messageId) {
      return (await vaultPromise).load(messageId);
    },
    async refreshKeyPackage() {
      return runStateOperation(async () => {
        const keyPackage = state.create_key_package(new Uint8Array(identity));
        await persist();
        await request("/api/devices/" + encodeURIComponent(deviceId) + "/key-package", {
          method: "PUT",
          body: JSON.stringify({
            protocol_version: 1,
            bundle: base64UrlEncode(keyPackage),
          }),
        });
      });
    },
    encodeEnvelope: base64UrlEncode,
    decodeBundle: decodeBase64Url,
    wrapEnvelope,
    unwrapEnvelope,
  };
}
