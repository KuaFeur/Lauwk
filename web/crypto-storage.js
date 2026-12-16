const DATABASE_NAME = "lauwk-crypto-state";
const DATABASE_VERSION = 1;
const STORE_NAME = "device-snapshots";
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
      if (!database.objectStoreNames.contains(STORE_NAME)) {
        database.createObjectStore(STORE_NAME);
      }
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

function createTransaction(database, mode) {
  try {
    return database.transaction(STORE_NAME, mode, { durability: "strict" });
  } catch {
    return database.transaction(STORE_NAME, mode);
  }
}

/**
 * Load an encrypted OpenMLS state snapshot for one account/device pair.
 * Returns null when this browser has no local state for that device.
 */
export async function loadDeviceCryptoState(accountId, deviceId) {
  const key = storageKey(accountId, deviceId);
  const database = await openDatabase();
  const transaction = createTransaction(database, "readonly");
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
  return { snapshot: new Uint8Array(bytes), signaturePublicKey, identity };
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
export async function saveEncryptedSnapshot(accountId, deviceId, snapshot, signaturePublicKey = null, identity = null) {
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
  const transaction = createTransaction(database, "readwrite");
  const done = transactionResult(transaction);
  transaction.objectStore(STORE_NAME).put({
    formatVersion: SNAPSHOT_FORMAT_VERSION,
    snapshot: bytes,
    signaturePublicKey: publicKeyBytes,
    identity: identityBytes,
    updatedAt: new Date().toISOString(),
  }, key);
  await done;
}

/** Remove one device's local encrypted state. */
export async function deleteEncryptedSnapshot(accountId, deviceId) {
  const key = storageKey(accountId, deviceId);
  const database = await openDatabase();
  const transaction = createTransaction(database, "readwrite");
  const done = transactionResult(transaction);
  transaction.objectStore(STORE_NAME).delete(key);
  await done;
}

/** Remove every locally stored device snapshot for an account. */
export async function deleteAccountSnapshots(accountId) {
  const uuid = /^[0-9a-f]{8}-[0-9a-f]{4}-[1-8][0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i;
  if (typeof accountId !== "string" || !uuid.test(accountId)) {
    throw new TypeError("Invalid account identifier.");
  }

  const prefix = `${accountId.toLowerCase()}:`;
  const database = await openDatabase();
  const transaction = createTransaction(database, "readwrite");
  const done = transactionResult(transaction);
  const store = transaction.objectStore(STORE_NAME);
  const cursorRequest = store.openCursor();
  cursorRequest.onsuccess = () => {
    const cursor = cursorRequest.result;
    if (!cursor) return;
    if (typeof cursor.key === "string" && cursor.key.startsWith(prefix)) {
      cursor.delete();
    }
    cursor.continue();
  };
  await done;
}
