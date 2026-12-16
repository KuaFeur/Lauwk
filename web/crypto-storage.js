const DATABASE_NAME = "lauwk-crypto-state";
const DATABASE_VERSION = 2;
const STORE_NAME = "device-snapshots";
const MESSAGE_STORE = "local-messages";
const VAULT_STORE = "local-vaults";
const SNAPSHOT_FORMAT_VERSION = 1;
const MAX_SNAPSHOT_BYTES = 64 * 1024 * 1024;

let databasePromise;

function storageKey(accountId, deviceId) {
  const uuid = /^[0-9a-f]{8}-[0-9a-f]{4}-[1-8][0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i;
  if (typeof accountId !== "string" || !uuid.test(accountId)) {
    throw new TypeError("Invalid account identifier.");
  }
  if (typeof deviceId !== "string" || !uuid.test(deviceId)) {
    throw new TypeError("Invalid device identifier.");
  }
  return `${accountId.toLowerCase()}:${deviceId.toLowerCase()}`;
}

function openDatabase() {
  if (databasePromise) return databasePromise;
  if (!("indexedDB" in globalThis)) {
    return Promise.reject(new Error("IndexedDB is unavailable in this browser."));
  }

  databasePromise = new Promise((resolve, reject) => {
    const request = indexedDB.open(DATABASE_NAME, DATABASE_VERSION);
    request.onupgradeneeded = () => {
      const database = request.result;
      if (!database.objectStoreNames.contains(STORE_NAME)) database.createObjectStore(STORE_NAME);
      if (!database.objectStoreNames.contains(MESSAGE_STORE)) database.createObjectStore(MESSAGE_STORE);
      if (!database.objectStoreNames.contains(VAULT_STORE)) database.createObjectStore(VAULT_STORE);
    };
    request.onsuccess = () => {
      const database = request.result;
      database.onversionchange = () => {
        database.close();
        databasePromise = undefined;
      };
      resolve(database);
    };
    request.onerror = () => {
      databasePromise = undefined;
      reject(request.error || new Error("Could not open encrypted local storage."));
    };
    request.onblocked = () => {
      databasePromise = undefined;
      reject(new Error("Encrypted local storage is blocked by another tab."));
    };
  });

  return databasePromise;
}

function requestResult(request) {
  return new Promise((resolve, reject) => {
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error || new Error("IndexedDB request failed."));
  });
}

function transactionResult(transaction) {
  return new Promise((resolve, reject) => {
    transaction.oncomplete = () => resolve();
    transaction.onerror = () => reject(transaction.error || new Error("IndexedDB transaction failed."));
    transaction.onabort = () => reject(transaction.error || new Error("IndexedDB transaction aborted."));
  });
}

function createTransaction(database, storeName, mode) {
  try {
    return database.transaction(storeName, mode, { durability: "strict" });
  } catch {
    return database.transaction(storeName, mode);
  }
}

/**
 * Provision a device-local secret without asking the user for a technical passphrase.
 * The secret is wrapped by a non-extractable WebCrypto key stored by the browser.
 * It never leaves this origin or the browser's IndexedDB.
 */
export async function getOrCreateDevicePassphrase(accountId, deviceId) {
  const key = storageKey(accountId, deviceId) + ":device-passphrase";
  if (!globalThis.crypto?.subtle) throw new Error("WebCrypto is unavailable in this browser.");
  const database = await openDatabase();
  const read = createTransaction(database, VAULT_STORE, "readonly");
  const readDone = transactionResult(read);
  let record = await requestResult(read.objectStore(VAULT_STORE).get(key));
  await readDone;

  if (!record) {
    const secret = crypto.getRandomValues(new Uint8Array(32));
    const wrappingKey = await crypto.subtle.generateKey(
      { name: "AES-GCM", length: 256 }, false, ["encrypt", "decrypt"]
    );
    const iv = crypto.getRandomValues(new Uint8Array(12));
    const ciphertext = await crypto.subtle.encrypt({ name: "AES-GCM", iv }, wrappingKey, secret);
    const candidate = { version: 1, wrappingKey, iv, ciphertext };
    const write = createTransaction(database, VAULT_STORE, "readwrite");
    const writeDone = transactionResult(write);
    const store = write.objectStore(VAULT_STORE);
    const current = await requestResult(store.get(key));
    if (!current) {
      store.put(candidate, key);
      record = candidate;
    } else {
      record = current;
    }
    await writeDone;
  }

  if (record.version !== 1 || !record.wrappingKey || !record.iv || !record.ciphertext) {
    throw new Error("Le secret local de cet appareil est invalide.");
  }
  let secret;
  try {
    secret = new Uint8Array(await crypto.subtle.decrypt(
      { name: "AES-GCM", iv: new Uint8Array(record.iv) },
      record.wrappingKey,
      record.ciphertext
    ));
  } catch {
    throw new Error("Impossible de déverrouiller les clés locales de cet appareil.");
  }
  if (secret.byteLength !== 32) throw new Error("Le secret local de cet appareil est invalide.");
  let binary = "";
  for (const byte of secret) binary += String.fromCharCode(byte);
  return btoa(binary).replaceAll("+", "-").replaceAll("/", "_").replace(/=+$/g, "");
}

export async function setDevicePassphrase(accountId, deviceId, passphrase) {
  const bytes = new TextEncoder().encode(passphrase);
  if (bytes.byteLength < 16 || bytes.byteLength > 256) throw new TypeError("Invalid local device secret.");
  const key = storageKey(accountId, deviceId) + ":device-passphrase";
  const database = await openDatabase();
  const wrappingKey = await crypto.subtle.generateKey(
    { name: "AES-GCM", length: 256 }, false, ["encrypt", "decrypt"]
  );
  const iv = crypto.getRandomValues(new Uint8Array(12));
  const ciphertext = await crypto.subtle.encrypt({ name: "AES-GCM", iv }, wrappingKey, bytes);
  const transaction = createTransaction(database, VAULT_STORE, "readwrite");
  const done = transactionResult(transaction);
  transaction.objectStore(VAULT_STORE).put({ version: 1, wrappingKey, iv, ciphertext }, key);
  await done;
}

/**
 * Load an encrypted OpenMLS state snapshot for one account/device pair.
 * Returns null when this browser has no local state for that device.
 */
export async function loadDeviceCryptoState(accountId, deviceId) {
  const key = storageKey(accountId, deviceId);
  const database = await openDatabase();
  const transaction = createTransaction(database, STORE_NAME, "readonly");
  const done = transactionResult(transaction);
  const record = await requestResult(transaction.objectStore(STORE_NAME).get(key));
  await done;

  if (record == null) return null;
  if (record.formatVersion !== SNAPSHOT_FORMAT_VERSION) {
    throw new Error("Unsupported encrypted snapshot format.");
  }
  const bytes = record.snapshot instanceof Uint8Array
    ? record.snapshot
    : new Uint8Array(record.snapshot);
  if (bytes.byteLength === 0 || bytes.byteLength > MAX_SNAPSHOT_BYTES) {
    throw new Error("Invalid encrypted snapshot size.");
  }
  const signaturePublicKey = record.signaturePublicKey == null
    ? null
    : new Uint8Array(record.signaturePublicKey);
  const identity = record.identity == null ? null : new Uint8Array(record.identity);
  if (identity && (identity.byteLength === 0 || identity.byteLength > 256)) {
    throw new Error("Invalid stored MLS identity.");
  }
  return { snapshot: new Uint8Array(bytes), signaturePublicKey, identity, processedMessages: record.processedMessages || {} };
}

/**
 * Load only the encrypted snapshot bytes for one account/device pair.
 */
export async function loadEncryptedSnapshot(accountId, deviceId) {
  const state = await loadDeviceCryptoState(accountId, deviceId);
  return state?.snapshot ?? null;
}

/**
 * Atomically persist an already-encrypted snapshot.
 * This must complete before an outbound MLS message is sent to the server.
 */
export async function saveEncryptedSnapshot(accountId, deviceId, snapshot, signaturePublicKey = null, identity = null, processedMessages = {}) {
  const key = storageKey(accountId, deviceId);
  const bytes = snapshot instanceof Uint8Array ? new Uint8Array(snapshot) : new Uint8Array(snapshot);
  if (bytes.byteLength === 0 || bytes.byteLength > MAX_SNAPSHOT_BYTES) {
    throw new RangeError("Encrypted snapshot size is outside the supported range.");
  }

  const publicKeyBytes = signaturePublicKey == null
    ? null
    : (signaturePublicKey instanceof Uint8Array ? new Uint8Array(signaturePublicKey) : new Uint8Array(signaturePublicKey));
  if (publicKeyBytes && (publicKeyBytes.byteLength === 0 || publicKeyBytes.byteLength > 16 * 1024)) {
    throw new RangeError("Invalid public signature key size.");
  }
  const identityBytes = identity == null ? null : (identity instanceof Uint8Array ? new Uint8Array(identity) : new Uint8Array(identity));
  if (identityBytes && (identityBytes.byteLength === 0 || identityBytes.byteLength > 256)) {
    throw new RangeError("Invalid MLS device identity.");
  }

  const database = await openDatabase();
  const transaction = createTransaction(database, STORE_NAME, "readwrite");
  const done = transactionResult(transaction);
  transaction.objectStore(STORE_NAME).put({
    formatVersion: SNAPSHOT_FORMAT_VERSION,
    snapshot: bytes,
    signaturePublicKey: publicKeyBytes,
    identity: identityBytes,
    processedMessages,
    updatedAt: new Date().toISOString(),
  }, key);
  await done;
}

/** Remove one device's local encrypted state. */
export async function deleteEncryptedSnapshot(accountId, deviceId) {
  const key = storageKey(accountId, deviceId);
  const database = await openDatabase();
  const transaction = database.transaction([STORE_NAME, MESSAGE_STORE, VAULT_STORE], "readwrite");
  const done = transactionResult(transaction);
  transaction.objectStore(STORE_NAME).delete(key);
  transaction.objectStore(VAULT_STORE).delete(key);
  const messages = transaction.objectStore(MESSAGE_STORE);
  const cursorRequest = messages.openCursor();
  cursorRequest.onsuccess = () => {
    const cursor = cursorRequest.result;
    if (!cursor) return;
    if (typeof cursor.key === "string" && cursor.key.startsWith(key + ":")) cursor.delete();
    cursor.continue();
  };
  await done;
}

export async function createLocalMessageVault(accountId, deviceId, passphrase) {
  const key = storageKey(accountId, deviceId);
  if (typeof passphrase !== "string" || new TextEncoder().encode(passphrase).length < 16) {
    throw new TypeError("Invalid local vault passphrase.");
  }
  if (!globalThis.crypto?.subtle) throw new Error("WebCrypto is unavailable in this browser.");
  const database = await openDatabase();
  const transaction = createTransaction(database, VAULT_STORE, "readwrite");
  const done = transactionResult(transaction);
  const store = transaction.objectStore(VAULT_STORE);
  let metadata = await requestResult(store.get(key));
  if (!metadata) {
    metadata = { salt: crypto.getRandomValues(new Uint8Array(16)), version: 1 };
    store.put(metadata, key);
  }
  await done;
  if (metadata.version !== 1 || !metadata.salt) throw new Error("Unsupported local message vault.");
  const material = await crypto.subtle.importKey(
    "raw", new TextEncoder().encode(passphrase), "PBKDF2", false, ["deriveKey"]
  );
  const vaultKey = await crypto.subtle.deriveKey(
    { name: "PBKDF2", salt: new Uint8Array(metadata.salt), iterations: 600000, hash: "SHA-256" },
    material,
    { name: "AES-GCM", length: 256 },
    false,
    ["encrypt", "decrypt"]
  );

  return {
    async save(messageId, plaintext) {
      if (typeof messageId !== "string" || messageId.length > 128) throw new TypeError("Invalid message identifier.");
      const iv = crypto.getRandomValues(new Uint8Array(12));
      const additionalData = new TextEncoder().encode(key + ":" + messageId);
      const ciphertext = await crypto.subtle.encrypt(
        { name: "AES-GCM", iv, additionalData },
        vaultKey,
        new TextEncoder().encode(String(plaintext))
      );
      const tx = createTransaction(database, MESSAGE_STORE, "readwrite");
      const complete = transactionResult(tx);
      tx.objectStore(MESSAGE_STORE).put({ iv, ciphertext, version: 1 }, key + ":" + messageId);
      await complete;
    },
    async load(messageId) {
      const tx = createTransaction(database, MESSAGE_STORE, "readonly");
      const complete = transactionResult(tx);
      const record = await requestResult(tx.objectStore(MESSAGE_STORE).get(key + ":" + messageId));
      await complete;
      if (!record) return null;
      if (record.version !== 1) throw new Error("Unsupported local message cache format.");
      const additionalData = new TextEncoder().encode(key + ":" + messageId);
      const plaintext = await crypto.subtle.decrypt(
        { name: "AES-GCM", iv: new Uint8Array(record.iv), additionalData },
        vaultKey,
        record.ciphertext
      );
      return new TextDecoder().decode(plaintext);
    },
  };
}

/** Remove every locally stored device snapshot for an account. */
export async function deleteAccountSnapshots(accountId) {
  const uuid = /^[0-9a-f]{8}-[0-9a-f]{4}-[1-8][0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i;
  if (typeof accountId !== "string" || !uuid.test(accountId)) {
    throw new TypeError("Invalid account identifier.");
  }
  const prefix = `${accountId.toLowerCase()}:`;
  const database = await openDatabase();
  const transaction = database.transaction([STORE_NAME, MESSAGE_STORE, VAULT_STORE], "readwrite");
  const done = transactionResult(transaction);
  for (const name of [STORE_NAME, MESSAGE_STORE, VAULT_STORE]) {
    const cursorRequest = transaction.objectStore(name).openCursor();
    cursorRequest.onsuccess = () => {
      const cursor = cursorRequest.result;
      if (!cursor) return;
      if (typeof cursor.key === "string" && cursor.key.startsWith(prefix)) cursor.delete();
      cursor.continue();
    };
  }
  await done;
}
