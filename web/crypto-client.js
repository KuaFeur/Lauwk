import init, { LauwkCryptoState } from "./crypto-pkg/lauwk_crypto_prototype.js";
import {
  loadDeviceCryptoState,
  saveEncryptedSnapshot,
} from "./crypto-storage.js";

let wasmReady;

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
  await saveEncryptedSnapshot(accountId, deviceId, snapshot, signaturePublicKey, identity);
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
  const passphrase = window.prompt(
    "Déverrouillez le chiffrement local avec votre phrase secrète (16 caractères minimum). Elle n’est jamais envoyée au serveur.",
  );
  if (passphrase == null) return null;
  if (new TextEncoder().encode(passphrase).length < 16) {
    throw new Error("La phrase secrète locale doit contenir au moins 16 octets.");
  }

  wasmReady ??= init();
  await wasmReady;

  const storageKey = "lauwk-device-" + accountId;
  let deviceId = localStorage.getItem(storageKey);
  let localState = deviceId ? await loadDeviceCryptoState(accountId, deviceId) : null;

  if (deviceId && localState?.snapshot) {
    const context = new TextEncoder().encode(accountId + "/" + deviceId);
    let state = new LauwkCryptoState(
      passphrase,
      context,
      localState.snapshot,
      localState.signaturePublicKey,
      localState.identity,
    );
    try {
      await request("/api/devices/" + encodeURIComponent(deviceId) + "/bind", {
        method: "POST",
        body: JSON.stringify({}),
      });
    } catch (error) {
      if (error.status !== 409) {
        const devices = await request("/api/devices");
        if (!devices.some(device => device.id === deviceId)) {
          throw new Error("Cet appareil a été révoqué. Il faut en enregistrer un nouveau ; ses anciennes clés ne seront pas réutilisées.");
        }
      } else {
        const devices = await request("/api/devices");
        if (!devices.some(device => device.id === deviceId)) throw error;
      }
    }
    const identity = localState.identity;
    const signaturePublicKey = localState.signaturePublicKey;
    return createCryptoFacade({ state, accountId, deviceId, identity, signaturePublicKey, request });
  }

  deviceId = createDeviceId();
  localStorage.setItem(storageKey, deviceId);
  const identity = new TextEncoder().encode(accountId + ":" + deviceId);
  const context = new TextEncoder().encode(accountId + "/" + deviceId);
  const state = new LauwkCryptoState(passphrase, context, null, null, null);
  const keys = await registerDevice(request, state, accountId, deviceId, identity);
  return createCryptoFacade({ state, accountId, deviceId, ...keys, request });
}

function createCryptoFacade({ state, accountId, deviceId, identity, signaturePublicKey, request }) {
  async function persist() {
    const snapshot = state.export_snapshot();
    await saveEncryptedSnapshot(accountId, deviceId, snapshot, signaturePublicKey, identity);
  }

  return {
    deviceId,
    hasGroup(conversationId) {
      return state.has_group(uuidBytes(conversationId));
    },
    async createGroup(conversationId) {
      const result = state.create_group(uuidBytes(conversationId));
      await persist();
      return result;
    },
    async addMember(conversationId, keyPackage) {
      const result = state.add_member(uuidBytes(conversationId), keyPackage);
      await persist();
      return {
        commit: new Uint8Array(result.commit),
        welcome: new Uint8Array(result.welcome),
      };
    },
    async mergePendingCommit(conversationId) {
      state.merge_pending_commit(uuidBytes(conversationId));
      await persist();
    },
    async processWelcome(welcome) {
      const groupId = state.process_welcome(new Uint8Array(welcome));
      await persist();
      return new Uint8Array(groupId);
    },
    async encryptMessage(conversationId, plaintext) {
      const encrypted = state.encrypt_message(uuidBytes(conversationId), new Uint8Array(plaintext));
      await persist();
      return new Uint8Array(encrypted);
    },
    async processMessage(conversationId, envelope) {
      const plaintext = state.process_message(uuidBytes(conversationId), new Uint8Array(envelope));
      await persist();
      return new Uint8Array(plaintext);
    },
    async refreshKeyPackage() {
      const keyPackage = state.create_key_package(new Uint8Array(identity));
      await persist();
      await request("/api/devices/" + encodeURIComponent(deviceId) + "/key-package", {
        method: "PUT",
        body: JSON.stringify({
          protocol_version: 1,
          bundle: base64UrlEncode(keyPackage),
        }),
      });
    },
    encodeEnvelope: base64UrlEncode,
  };
}
