(() => {
  const $ = (selector, root = document) => root.querySelector(selector);
  const $$ = (selector, root = document) => [...root.querySelectorAll(selector)];
  const authView = $("#auth-view");
  const appView = $("#app-view");
  const loginTab = $("#login-tab");
  const registerTab = $("#register-tab");
  const loginForm = $("#login-panel");
  const registerForm = $("#register-panel");
  const loginSecondFactorForm = $("#login-second-factor");
  let pendingLogin = null;
  const authStatus = $("#auth-status");
  const createDialog = $("#create-dialog");
  const settingsDialog = $("#settings-dialog");
  let currentUser = null;
  let cryptoClient = null;
  let selectedMembers = [];
  let activePage = "discussions";
  let activeFilter = "all";
  let conversations = [];
  let selectedConversation = null;
  const conversationDrafts = new Map();
  let activeCall = null;
  let pendingIncomingCall = null;
  let callConnection = null;
  let localCallStream = null;
  let callSignalCursor = 0;
  let pendingIceCandidates = [];
  let callSignalTimer = null;
  let incomingCallTimer = null;
  let messagePollTimer = null;
  let conversationPollTimer = null;
  let liveEventSource = null;
  let refreshingConversations = false;
  let loadingMessages = false;
  let loadingConversationId = null;
  let queuedMessageConversation = null;
  let renderedMessageSnapshot = new Map();
  let replyTarget = null;
  let reactionsByMessage = new Map();
  const joinedDeviceConversations = new Set();
  const conversationCryptoErrors = new Map();
  const deviceSyncAt = new Map();
  const deviceSyncPromises = new Map();
  const KEY_PACKAGE_REFRESH_INTERVAL_MS = 24 * 60 * 60 * 1000;
  const MLS_SYNC_PAGE_SIZE = 50;
  const MLS_SYNC_MAX_PAGES = 200;
  const MLS_SYNC_REFRESH_INTERVAL_MS = 30_000;
  const mlsHistorySyncAt = new Map();
  let keyPackageRefreshAt = 0;
  let keyPackageRefreshPromise = null;

  async function refreshDeviceKeyPackage(force = false) {
    if (!cryptoClient) return;
    if (!force && Date.now() - keyPackageRefreshAt < KEY_PACKAGE_REFRESH_INTERVAL_MS) return;
    if (keyPackageRefreshPromise) return keyPackageRefreshPromise;
    keyPackageRefreshPromise = (async () => {
      await cryptoClient.refreshKeyPackage();
      keyPackageRefreshAt = Date.now();
    })();
    try {
      await keyPackageRefreshPromise;
    } finally {
      keyPackageRefreshPromise = null;
    }
  }

  function readableError(error, fallback = "Une erreur inattendue est survenue.") {
    if (typeof error === "string" && error.trim()) return error.trim();
    if (error !== undefined && error !== null) {
      try {
        const message = error.message;
        if (typeof message === "string" && message.trim()) return message.trim();
      } catch {}
      try {
        const rendered = String(error);
        if (rendered && rendered !== "[object Object]") return rendered;
      } catch {}
      try {
        const serialized = JSON.stringify(error);
        if (serialized && serialized !== "{}") return serialized;
      } catch {}
    }
    return fallback;
  }

  async function request(path, options = {}) {
    const response = await fetch(path, {
      credentials: "same-origin",
      cache: "no-store",
      ...options,
      headers: {
        ...(options.body ? { "Content-Type": "application/json" } : {}),
        ...(options.headers || {})
      }
    });
    if (response.status === 204) return null;
    const data = await response.json().catch(() => ({}));
    if (!response.ok) {
      const error = new Error(data.error || "Une erreur est survenue.");
      error.status = response.status;
      throw error;
    }
    return data;
  }

  function showAuthStatus(message, success = false) {
    authStatus.textContent = message;
    authStatus.classList.toggle("success", success);
    authStatus.hidden = !message;
  }

  function setAuthTab(tab) {
    const registering = tab === "register";
    loginTab.classList.toggle("active", !registering);
    registerTab.classList.toggle("active", registering);
    loginTab.setAttribute("aria-selected", String(!registering));
    registerTab.setAttribute("aria-selected", String(registering));
    loginForm.hidden = registering;
    registerForm.hidden = !registering;
    $("#auth-title").textContent = registering ? "Créez votre espace." : "Ravi de vous revoir.";
    showAuthStatus("");
    pendingLogin = null;
    loginSecondFactorForm.hidden = true;
    $("#login-credentials").hidden = false;
  }

  function setBusy(form, busy, label = "Connexion…") {
    const button = $('button[type="submit"]', form);
    if (!button) return;
    if (busy) {
      if (!button.dataset.idleHtml) button.dataset.idleHtml = button.innerHTML;
      button.disabled = true;
      button.classList.add("is-loading");
      button.setAttribute("aria-busy", "true");
      button.innerHTML = '<span class="button-spinner" aria-hidden="true"></span><span>' + label + '</span>';
    } else {
      button.disabled = false;
      button.classList.remove("is-loading");
      button.setAttribute("aria-busy", "false");
      if (button.dataset.idleHtml) {
        button.innerHTML = button.dataset.idleHtml;
        delete button.dataset.idleHtml;
      }
    }
  }

  function setButtonBusy(button, busy, label = "Vérification…") {
    if (!button) return;
    if (busy) {
      if (!button.dataset.idleHtml) button.dataset.idleHtml = button.innerHTML;
      button.disabled = true;
      button.classList.add("is-loading");
      button.setAttribute("aria-busy", "true");
      button.innerHTML = '<span class="button-spinner" aria-hidden="true"></span><span>' + label + '</span>';
    } else {
      button.disabled = false;
      button.classList.remove("is-loading");
      button.setAttribute("aria-busy", "false");
      if (button.dataset.idleHtml) {
        button.innerHTML = button.dataset.idleHtml;
        delete button.dataset.idleHtml;
      }
    }
  }

  function initials(username) {
    return (username || "?").trim().slice(0, 1).toUpperCase();
  }

  function renderConversationAvatar(element, member, label) {
    element.replaceChildren(document.createTextNode(initials(label)));
    element.style.backgroundImage = "";
    element.setAttribute("aria-label", "Profil de " + label);
    if (!member?.avatar_url) return;

    const image = document.createElement("img");
    image.className = "avatar-photo";
    image.alt = "";
    image.loading = "lazy";
    image.decoding = "async";
    image.src = member.avatar_url;
    image.addEventListener("error", () => image.remove(), { once: true });
    element.append(image);
  }

  async function showAccount(user) {
    pendingLogin = null;
    currentUser = user;
    authView.hidden = true;
    appView.hidden = false;
    $("#profile-username").textContent = user.username;
    $("#settings-username").textContent = user.username;
    const initial = initials(user.username);
    ["#nav-avatar", "#mobile-avatar", "#profile-avatar"].forEach(selector => {
      $(selector).textContent = initial;
      $(selector).setAttribute("aria-label", "Profil de " + user.username);
    });
    showPage("discussions");
    $("#create-crypto-hint").hidden = false;
    $("#create-crypto-hint").querySelector("span:last-child").textContent = "Préparation sécurisée de cet appareil…";
    await loadProfile();
    $("#crypto-status").hidden = true;
    try {
      const { initializeCrypto } = await import("./crypto-client.js");
      cryptoClient = await initializeCrypto(user.id, request);
      if (cryptoClient) {
        // initializeCrypto registers a new KeyPackage or refreshes the restored device.
        keyPackageRefreshAt = Date.now();
        $("#crypto-status").hidden = true;
        $("#create-crypto-hint").hidden = true;
        await loadConversations();
      } else {
        $("#crypto-status").hidden = false;
        $("#crypto-status").textContent = "Impossible de préparer cet appareil pour vos discussions.";
        $("#create-crypto-hint").querySelector("span:last-child").textContent = "La préparation sécurisée a échoué. Reconnectez-vous pour réessayer.";
        conversations = [];
        renderConversationList();
      }
    } catch (error) {
      cryptoClient = null;
      $("#crypto-status").hidden = false;
      $("#crypto-status").textContent = "Impossible de préparer cet appareil : " + readableError(error);
      $("#create-crypto-hint").querySelector("span:last-child").textContent = "Préparation impossible : " + readableError(error);
      conversations = [];
      renderConversationList();
    }
    if (incomingCallTimer) clearInterval(incomingCallTimer);
    incomingCallTimer = setInterval(pollIncomingCalls, 2500);
    connectLiveEvents();
  }

  async function submitAuth(form, path) {
    const payload = Object.fromEntries(new FormData(form).entries());
    setBusy(form, true, path === "register" ? "Création du compte…" : "Connexion…");
    showAuthStatus("");
    try {
      const result = await request("/api/auth/" + path, {
        method: "POST",
        body: JSON.stringify(payload)
      });
      if (path === "login" && result.two_factor_required) {
        pendingLogin = {
          challengeId: result.challenge_id,
          username: payload.username,
          password: payload.password,
          passkeyAvailable: result.passkey_available === true,
        };
        $("#login-credentials").hidden = true;
        loginSecondFactorForm.hidden = false;
        $("#login-second-factor-passkey").hidden = !pendingLogin.passkeyAvailable;
        $("#login-second-factor-code").value = "";
        $("#login-second-factor-code").focus();
        return;
      }
      await showAccount(result.user);
    } catch (error) {
      showAuthStatus(readableError(error));
    } finally {
      setBusy(form, false);
    }
  }

  async function verifyLoginSecondFactor() {
    if (!pendingLogin) return;
    setBusy(loginSecondFactorForm, true, "Vérification…");
    showAuthStatus("");
    try {
      const result = await request("/api/auth/login/verify", {
        method: "POST",
        body: JSON.stringify({
          challenge_id: pendingLogin.challengeId,
          password: pendingLogin.password,
          otp: $("#login-second-factor-code").value.trim(),
        }),
      });
      pendingLogin = null;
      await showAccount(result.user);
    } catch (error) {
      showAuthStatus(readableError(error));
      $("#login-second-factor-code").select();
    } finally {
      setBusy(loginSecondFactorForm, false);
    }
  }

  function showPage(page) {
    activePage = page;
    $$(".page").forEach(section => {
      const selected = section.id === "page-" + page;
      section.hidden = !selected;
      section.classList.toggle("active", selected);
    });
    $$("[data-page]").forEach(button => {
      const selected = button.dataset.page === page;
      button.classList.toggle("active", selected);
      if (selected) button.setAttribute("aria-current", "page");
      else button.removeAttribute("aria-current");
    });
    if (page !== "discussions") {
      $("#page-discussions").classList.remove("chat-open");
      if (messagePollTimer) clearInterval(messagePollTimer);
      messagePollTimer = null;
    }
    if (page === "calls") loadCallHistory();
  }

  function conversationTitle(conversation) {
    if (conversation.kind === "group") return conversation.name || "Groupe privé";
    const other = (conversation.members || []).find(member => member.user_id !== currentUser?.id);
    return other?.username || "Utilisateur inconnu";
  }

  function renderConversationList() {
    const list = $("#conversation-list");
    const query = $("#conversation-search").value.trim().toLocaleLowerCase();
    const filtered = conversations.filter(conversation => {
      const title = conversationTitle(conversation).toLocaleLowerCase();
      const matchesQuery = !query || title.includes(query);
      const matchesFilter = activeFilter === "all" || conversation.kind === activeFilter;
      return matchesQuery && matchesFilter;
    });

    if (!filtered.length) {
      list.innerHTML = "";
      const empty = document.createElement("div");
      empty.className = "list-empty";
      const icon = document.createElement("span");
      icon.className = "material-symbols-rounded";
      icon.textContent = "forum";
      const title = document.createElement("strong");
      title.textContent = query ? "Aucun résultat" : "Vos discussions apparaîtront ici";
      const description = document.createElement("p");
      description.textContent = query
        ? "Essayez un autre pseudonyme."
        : "Commencez une conversation privée ou créez un groupe.";
      empty.append(icon, title, description);
      if (!query) {
        const button = document.createElement("button");
        button.className = "text-button";
        button.type = "button";
        button.textContent = "Créer une discussion ";
        const arrow = document.createElement("span");
        arrow.className = "material-symbols-rounded";
        arrow.textContent = "arrow_forward";
        button.append(arrow);
        button.addEventListener("click", openCreateDialog);
        empty.append(button);
      }
      list.append(empty);
      return;
    }

    list.innerHTML = "";
    filtered.forEach(conversation => {
      const button = document.createElement("button");
      button.type = "button";
      button.className = "conversation-item";
      button.dataset.conversationId = conversation.id;
      const avatar = document.createElement("span");
      avatar.className = "conversation-avatar";
      const peer = conversation.kind === "direct"
        ? (conversation.members || []).find(member => member.user_id !== currentUser?.id)
        : null;
      renderConversationAvatar(avatar, peer, conversationTitle(conversation));
      const body = document.createElement("span");
      body.className = "conversation-item-body";
      const name = document.createElement("strong");
      name.textContent = conversationTitle(conversation);
      const detail = document.createElement("span");
      detail.textContent = conversation.kind === "group"
        ? (conversation.members?.length || 0) + " membres"
        : "Conversation privée";
      body.append(name, detail);
      const kind = document.createElement("span");
      kind.className = "material-symbols-rounded conversation-kind";
      kind.textContent = conversation.kind === "group" ? "groups" : "lock";
      button.append(avatar, body, kind);
      button.addEventListener("click", () => openConversation(conversation));
      list.append(button);
    });
  }

  async function loadConversations() {
    try {
      conversations = await request("/api/conversations");
      if (cryptoClient) {
        await Promise.all(conversations.filter(item => item.kind === "group" && !item.name).map(async item => {
          try { item.name = await cryptoClient.loadLocalMessage("group-name:" + item.id) || undefined; }
          catch {}
        }));
      }
      renderConversationList();
    } catch (error) {
      // The API intentionally requires a registered cryptographic device.
      // Keep the empty state rather than suggesting that messages are available.
      conversations = [];
      renderConversationList();
      const empty = $(".list-empty", $("#conversation-list"));
      if (empty) {
        const description = $("p", empty);
        if (description) description.textContent =
          "Impossible de charger vos discussions sur cet appareil. " + readableError(error);
      }
    }
  }

  function connectLiveEvents() {
    if (liveEventSource) liveEventSource.close();
    liveEventSource = new EventSource("/api/events");
    let hasOpened = false;
    liveEventSource.onopen = () => {
      if (hasOpened) {
        // Recover changes missed while Safari suspended the page or the network dropped.
        void refreshConversationList();
        if (selectedConversation) void loadConversationMessages(selectedConversation);
      }
      hasOpened = true;
    };
    const handleConversationEvent = event => {
      let payload;
      try { payload = JSON.parse(event.data); } catch { return; }
      void refreshConversationList();
      if (selectedConversation?.id === payload.conversation_id) {
        void loadConversationMessages(selectedConversation);
      }
    };
    liveEventSource.addEventListener("message", handleConversationEvent);
    liveEventSource.addEventListener("reaction", handleConversationEvent);
    liveEventSource.addEventListener("conversation", handleConversationEvent);
    liveEventSource.onerror = () => {
      // EventSource reconnects automatically; keep the UI and composer untouched.
    };
  }

  async function refreshConversationList() {
    if (refreshingConversations || !cryptoClient) return;
    refreshingConversations = true;
    try {
      await refreshDeviceKeyPackage(false);
      const previousNames = new Map(conversations.map(item => [item.id, item.name]));
      const latest = await request("/api/conversations");
      conversations = latest.map(item => ({ ...item, name: item.name || previousNames.get(item.id) }));
      if (selectedConversation) {
        const refreshed = conversations.find(item => item.id === selectedConversation.id);
        if (refreshed) {
          selectedConversation = refreshed;
          const title = conversationTitle(refreshed);
          $("#chat-title").textContent = title;
          $("#chat-subtitle").textContent = refreshed.kind === "group"
            ? (refreshed.members?.length || 0) + " membres"
            : "Conversation privée";
          const peer = refreshed.kind === "direct"
            ? (refreshed.members || []).find(member => member.user_id !== currentUser?.id)
            : null;
          renderConversationAvatar($("#chat-avatar"), peer, title);
        }
      }
      renderConversationList();
      // Retry pending MLS device invitations for direct conversations and groups.
      // Direct chats must also retry when the other participant registers their device later.
      for (const conversation of conversations) {
        // The active chat is synchronized by loadConversationMessages, which keeps
        // its composer disabled while processing MLS events and invitations.
        if (selectedConversation?.id === conversation.id) continue;
        if (!(await cryptoClient.hasGroup(conversation.id))) continue;
        const ownMembership = (conversation.members || []).find(member => member.user_id === currentUser?.id);
        if (ownMembership?.role !== "owner") continue;
        try {
          await invitePendingDevices(conversation);
        } catch (error) {
          if (selectedConversation?.id === conversation.id) {
            $("#crypto-status").hidden = false;
            $("#crypto-status").textContent = "Impossible de sécuriser la conversation : " + readableError(error);
          }
        }
      }
    } catch {
      // A transient poll failure must not clear the locally rendered inbox.
    } finally {
      refreshingConversations = false;
    }
  }

  function messageVersionKey(message) {
    return message.id + ":" + (message.edited_at || "") + ":" + (message.deleted ? "1" : "0");
  }

  async function sendProtocolEnvelope(conversationId, kind, payload, recipientDeviceId = null, messageId = crypto.randomUUID()) {
    const client = cryptoClient;
    const envelope = client.wrapEnvelope(kind, payload);
    const result = await request("/api/conversations/" + encodeURIComponent(conversationId) + "/messages", {
      method: "POST",
      body: JSON.stringify({
        id: messageId,
        device_id: client.deviceId,
        protocol_version: 1,
        envelope: client.encodeEnvelope(envelope),
        reply_to_message_id: null,
        attachment_ids: [],
        recipient_device_id: recipientDeviceId,
      }),
    });
    try {
      await client.markProcessed(conversationId, messageVersionKey(result));
    } catch (stateError) {
      // The server accepted this protocol event; do not treat a local acknowledgement
      // failure as a failed delivery or leave an accepted MLS commit unmerged.
      console.error("Événement MLS envoyé, accusé local non enregistré.", stateError);
    }
    return result;
  }

  async function invitePendingDevices(conversation) {
    const conversationId = conversation.id;
    const activeSync = deviceSyncPromises.get(conversationId);
    if (activeSync) return activeSync;

    const lastSync = deviceSyncAt.get(conversationId) || 0;
    if (Date.now() - lastSync < 5_000) return false;
    deviceSyncAt.set(conversationId, Date.now());

    const syncPromise = (async () => {
      const client = cryptoClient;
      let claimed = false;
      let invited = false;
      try {
        const targets = await request("/api/conversations/" + encodeURIComponent(conversationId) + "/device-joins/claim", {
          method: "POST", body: JSON.stringify({}),
        });
        claimed = true;
        for (const target of targets) {
          const keyPackage = client.decodeBundle(target.bundle);
          const expectedIdentity = new TextEncoder().encode(target.user_id + ":" + target.device_id);
          const membership = await client.addMember(conversationId, keyPackage, expectedIdentity);
          if (membership.alreadyMember) {
            // The previous attempt already committed this device to MLS. A missing
            // acknowledgement must never trigger a duplicate Add proposal.
            continue;
          }
          await sendProtocolEnvelope(conversationId, "commit", membership.commit);
          await client.mergePendingCommit(conversationId);
          await sendProtocolEnvelope(conversationId, "welcome", membership.welcome, target.device_id);
          invited = true;
        }
        if (invited && conversation.kind === "group" && conversation.name) {
          const metadataId = crypto.randomUUID();
          const encryptedName = await client.encryptMessage(conversationId, new TextEncoder().encode(conversation.name), metadataId);
          const metadataEnvelope = client.wrapEnvelope("metadata", encryptedName);
          await sendProtocolEnvelope(conversationId, "metadata", encryptedName, null, metadataId);
          await request("/api/conversations/" + encodeURIComponent(conversationId) + "/metadata", {
            method: "PATCH",
            body: JSON.stringify({ envelope: client.encodeEnvelope(metadataEnvelope) }),
          });
        }
        return invited;
      } catch (error) {
        if (error.status === 409) return false;
        throw error;
      } finally {
        if (claimed) {
          try {
            await request("/api/conversations/" + encodeURIComponent(conversationId) + "/device-joins/claim", {
              method: "DELETE", body: JSON.stringify({}),
            });
          } catch {}
        }
      }
    })();

    deviceSyncPromises.set(conversationId, syncPromise);
    try {
      return await syncPromise;
    } finally {
      if (deviceSyncPromises.get(conversationId) === syncPromise) {
        deviceSyncPromises.delete(conversationId);
      }
    }
  }

  async function loadMlsSyncMessages(conversationId, force = false) {
    const lastSync = mlsHistorySyncAt.get(conversationId) || 0;
    if (!force && Date.now() - lastSync < MLS_SYNC_REFRESH_INTERVAL_MS) return [];

    const collected = [];
    let before = null;
    for (let page = 0; page <= MLS_SYNC_MAX_PAGES; page++) {
      const cursor = before ? "&before=" + encodeURIComponent(before) : "";
      const batch = await request(
        "/api/conversations/" + encodeURIComponent(conversationId) + "/messages?sync=true" + cursor
      );
      if (!Array.isArray(batch)) throw new Error("Réponse de synchronisation MLS invalide.");
      collected.push(...batch);
      if (batch.length < MLS_SYNC_PAGE_SIZE) {
        mlsHistorySyncAt.set(conversationId, Date.now());
        return collected;
      }
      const oldest = batch[0]?.id;
      if (!oldest || oldest === before) {
        throw new Error("Le curseur de synchronisation MLS n’avance plus.");
      }
      before = oldest;
    }
    throw new Error("L’historique de changements MLS dépasse la limite de synchronisation.");
  }

  function mergeConversationMessages(...batches) {
    const byId = new Map();
    for (const batch of batches) {
      for (const message of batch || []) {
        const previous = byId.get(message.id);
        byId.set(message.id, previous ? { ...previous, ...message } : message);
      }
    }
    return [...byId.values()].sort((a, b) => {
      const difference = new Date(a.created_at) - new Date(b.created_at);
      return difference || String(a.id).localeCompare(String(b.id));
    });
  }

  async function ensurePrivateConversationReady(conversation) {
    const [messages, syncMessages] = await Promise.all([
      request("/api/conversations/" + encodeURIComponent(conversation.id) + "/messages"),
      loadMlsSyncMessages(conversation.id),
    ]);
    let hasGroup = await cryptoClient.hasGroup(conversation.id);
    const messagesForCrypto = mergeConversationMessages(messages, syncMessages);
    if (messagesForCrypto.length) {
      await processConversationEvents(
        conversation,
        messagesForCrypto.map(message => ({ ...message, eventType: "message" }))
      );
      hasGroup = await cryptoClient.hasGroup(conversation.id);
    }
    if (!hasGroup && messagesForCrypto.length === 0) {
      const ownMembership = (conversation.members || []).find(member => member.user_id === currentUser.id);
      if (ownMembership?.role === "owner") {
        await bootstrapConversationGroup(conversation);
        hasGroup = await cryptoClient.hasGroup(conversation.id);
      }
    }
    if (!hasGroup) {
      throw new Error("La sécurisation de cette conversation est en cours. Réessayez dans quelques instants.");
    }
    if (!joinedDeviceConversations.has(conversation.id)) {
      await request("/api/conversations/" + encodeURIComponent(conversation.id) + "/devices/self", {
        method: "POST", body: JSON.stringify({}),
      });
      joinedDeviceConversations.add(conversation.id);
    }
    await invitePendingDevices(conversation);
  }

  async function bootstrapConversationGroup(conversation) {
    const client = cryptoClient;
    if (!(await client.hasGroup(conversation.id))) {
      await client.createGroup(conversation.id);
    }
    if (!joinedDeviceConversations.has(conversation.id)) {
      await request("/api/conversations/" + encodeURIComponent(conversation.id) + "/devices/self", {
        method: "POST", body: JSON.stringify({}),
      });
      joinedDeviceConversations.add(conversation.id);
    }
    return invitePendingDevices(conversation);
  }

  async function processConversationEvents(conversation, events) {
    let hasGroup = await cryptoClient.hasGroup(conversation.id);
    for (const event of events) {
      if (event.eventType === "reaction") {
        const key = event.id + ":reaction";
        if (cryptoClient.isProcessed(conversation.id, key)) continue;
        if (!hasGroup) {
          await cryptoClient.markProcessed(conversation.id, key);
          continue;
        }
        try {
          const envelope = cryptoClient.unwrapEnvelope(event.envelope);
          if (envelope.kind !== "reaction") {
            await cryptoClient.markProcessed(conversation.id, key);
            continue;
          }
          if (event.actor_device_id === cryptoClient.deviceId) {
            await cryptoClient.markProcessed(conversation.id, key);
          } else {
            await cryptoClient.processMessage(conversation.id, envelope.payload, event.id, key);
          }
        } catch {
          await cryptoClient.markProcessed(conversation.id, key);
        }
        continue;
      }

      const message = event;
      const key = messageVersionKey(message);
      if (cryptoClient.isProcessed(conversation.id, key)) continue;
      if (message.deleted) {
        await cryptoClient.markProcessed(conversation.id, key);
        continue;
      }
      let envelope;
      try { envelope = cryptoClient.unwrapEnvelope(message.envelope); }
      catch {
        await cryptoClient.markProcessed(conversation.id, key);
        continue;
      }

      if (!hasGroup) {
        if (envelope.kind === "welcome") {
          if (message.recipient_device_id && message.recipient_device_id !== cryptoClient.deviceId) {
            await cryptoClient.markProcessed(conversation.id, key);
            continue;
          }
          try {
            await cryptoClient.processWelcome(envelope.payload, conversation.id, key);
            hasGroup = true;
            await request("/api/conversations/" + encodeURIComponent(conversation.id) + "/devices/self", {
              method: "POST", body: JSON.stringify({}),
            });
            joinedDeviceConversations.add(conversation.id);
            try { await refreshDeviceKeyPackage(true); }
            catch (refreshError) {
              if (selectedConversation?.id === conversation.id) {
                $("#crypto-status").hidden = false;
                $("#crypto-status").textContent = "Conversation sécurisée, mais le renouvellement des clés a échoué : " + readableError(refreshError);
              } else {
                console.error("Renouvellement de clés impossible pour " + conversation.id, refreshError);
              }
            }
          } catch (error) {
            let detail = readableError(error);
            try {
              // A rejected Welcome may have consumed the one-time init key. Publish a
              // fresh KeyPackage before asking the inviter to create a replacement Welcome.
              await refreshDeviceKeyPackage(true);
            } catch (refreshError) {
              detail += " · Renouvellement de la clé impossible : " + readableError(refreshError);
            }
            try {
              await cryptoClient.markProcessed(conversation.id, key);
            } catch (persistError) {
              detail += " · Sauvegarde de l’état impossible : " + readableError(persistError);
            }
            conversationCryptoErrors.set(conversation.id, detail);
            if (selectedConversation?.id === conversation.id) {
              $("#crypto-status").hidden = false;
              $("#crypto-status").textContent = "Impossible de sécuriser cette conversation : " + detail;
            } else {
              console.error("Impossible de sécuriser la conversation " + conversation.id + " :", detail);
            }
          }
        } else if (envelope.kind === "reaction") {
          // Keep encrypted reactions pending until this device receives its MLS Welcome.
        } else if (envelope.kind === "application" || envelope.kind === "metadata" || envelope.kind === "commit") {
          // Preserve encrypted history until this device joins the MLS group.
        } else {
          await cryptoClient.markProcessed(conversation.id, key);
        }
        continue;
      }

      if (envelope.kind === "welcome") {
        await cryptoClient.markProcessed(conversation.id, key);
      } else if (envelope.kind === "commit") {
        await cryptoClient.processMessage(conversation.id, envelope.payload, message.id, key);
      } else if (envelope.kind === "application" || envelope.kind === "metadata") {
        if (message.sender_device_id === cryptoClient.deviceId) {
          await cryptoClient.markProcessed(conversation.id, key);
        } else {
          const plaintext = await cryptoClient.processMessage(conversation.id, envelope.payload, message.id, key);
          if (envelope.kind === "metadata" && plaintext.length) {
            const metadata = new TextDecoder().decode(plaintext);
            if (metadata.length <= 128) {
              conversation.name = metadata;
              if (selectedConversation?.id === conversation.id) {
                $("#chat-title").textContent = metadata;
              }
              try { await cryptoClient.saveLocalMessage("group-name:" + conversation.id, metadata); } catch {}
              renderConversationList();
            }
          }
        }
      } else {
        await cryptoClient.markProcessed(conversation.id, key);
      }
    }
    return hasGroup || await cryptoClient.hasGroup(conversation.id);
  }

  function renderMessageList(conversation, messages) {
    const list = $("#message-list");
    const wasNearBottom = list.scrollHeight - list.scrollTop - list.clientHeight < 100;
    list.replaceChildren();
    for (const message of messages) {
      if (!message.deleted) {
        try {
          const envelope = cryptoClient.unwrapEnvelope(message.envelope);
          if (envelope.kind !== "application") continue;
        } catch (error) {
          console.warn("Enveloppe de message illisible :", message.id, error);
        }
      }
      const item = document.createElement("article");
      item.className = "message-bubble" + (message.sender_user_id === currentUser.id ? " own" : "");
      if (message.deleted) {
        const deleted = document.createElement("p");
        deleted.className = "message-deleted";
        deleted.textContent = "Message supprimé";
        item.append(deleted);
      } else {
        let attachmentMetadata = null;
        let groupInvitation = null;
        try {
          const parsed = JSON.parse(message.localText || "");
          if (parsed.type === "attachment") attachmentMetadata = parsed;
          if (parsed.type === "lauwk_group_invitation") groupInvitation = parsed;
        } catch {}
        if (groupInvitation && message.sender_user_id === currentUser.id) {
          const sent = document.createElement("p");
          sent.className = "message-text";
          sent.textContent = "Invitation envoyée pour le groupe « " + (groupInvitation.group_name || "Groupe privé") + " ».";
          item.append(sent);
        } else if (groupInvitation) {
          const card = document.createElement("section");
          card.className = "group-invitation-card";
          const heading = document.createElement("strong");
          heading.textContent = groupInvitation.inviter + " vous invite à rejoindre un groupe";
          const name = document.createElement("p");
          name.textContent = groupInvitation.group_name || "Groupe privé";
          const accept = document.createElement("button");
          accept.type = "button";
          accept.className = "primary-button";
          accept.textContent = "Rejoindre le groupe";
          accept.addEventListener("click", async () => {
            accept.disabled = true;
            try {
              const joined = await request("/api/group-invitations/" + encodeURIComponent(groupInvitation.invitation_id) + "/accept", {
                method: "POST", body: JSON.stringify({}),
              });
              await cryptoClient.saveLocalMessage("group-name:" + joined.conversation_id, groupInvitation.group_name || "Groupe privé");
              await loadConversations();
              const target = conversations.find(item => item.id === joined.conversation_id);
              if (target) {
                target.name = groupInvitation.group_name;
                openConversation(target);
              }
              accept.textContent = "Invitation acceptée";
            } catch (error) {
              accept.disabled = false;
              accept.textContent = readableError(error);
            }
          });
          const decline = document.createElement("button");
          decline.type = "button";
          decline.className = "outline-button";
          decline.textContent = "Refuser";
          decline.addEventListener("click", async () => {
            decline.disabled = true;
            try {
              await request("/api/group-invitations/" + encodeURIComponent(groupInvitation.invitation_id) + "/decline", {
                method: "POST", body: JSON.stringify({}),
              });
              accept.disabled = true;
              accept.textContent = "Invitation refusée";
              decline.remove();
            } catch (error) {
              decline.disabled = false;
              decline.textContent = readableError(error);
            }
          });
          card.append(heading, name, accept, decline);
          item.append(card);
        } else if (attachmentMetadata && message.attachment_ids?.includes(attachmentMetadata.attachment_id)) {
          const card = document.createElement("div");
          card.className = "attachment-card";
          const fileIcon = document.createElement("span");
          fileIcon.className = "material-symbols-rounded";
          fileIcon.textContent = attachmentMetadata.mime_type?.startsWith("image/") ? "image" : "draft";
          const details = document.createElement("div");
          const name = document.createElement("strong");
          name.textContent = attachmentMetadata.file_name || "Fichier";
          const size = document.createElement("span");
          size.textContent = (attachmentMetadata.plaintext_size / 1024 / 1024).toFixed(2) + " Mo";
          details.append(name, size);
          const download = document.createElement("button");
          download.type = "button";
          download.textContent = "Télécharger";
          download.addEventListener("click", async () => {
            download.disabled = true;
            try { await downloadEncryptedAttachment(message, attachmentMetadata); }
            catch (error) {
              if (selectedConversation?.id === attachmentMetadata.conversation_id) {
                $("#crypto-status").hidden = false;
                $("#crypto-status").textContent = "Téléchargement impossible : " + readableError(error);
              } else {
                console.error("Échec du téléchargement dans la conversation " + attachmentMetadata.conversation_id, error);
              }
            } finally { download.disabled = false; }
          });
          card.append(fileIcon, details, download);
          item.append(card);
        } else {
          const text = document.createElement("p");
          text.className = "message-text";
          text.textContent = message.localText || "Contenu local indisponible sur cet appareil.";
          item.append(text);
        }
      }
      if (message.reply_to_message_id) {
        const replied = messages.find(candidate => candidate.id === message.reply_to_message_id);
        const quote = document.createElement("div");
        quote.className = "message-reply-quote";
        quote.textContent = replied?.localText ? replied.localText.slice(0, 100) : "Message précédent";
        item.append(quote);
      }
      const meta = document.createElement("span");
      const date = new Date(message.created_at);
      meta.className = "message-meta";
      meta.textContent = (Number.isNaN(date.getTime()) ? "" : date.toLocaleTimeString("fr-FR", { hour: "2-digit", minute: "2-digit" })) + (message.edited_at ? " · Modifié" : "");
      item.append(meta);
      const reactions = reactionsByMessage.get(message.id) || [];
      if (reactions.length) {
        const reactionBar = document.createElement("div");
        reactionBar.className = "message-reactions";
        const icons = { like: "thumb_up", heart: "favorite", laugh: "sentiment_very_satisfied", celebrate: "celebration", surprised: "sentiment_surprised" };
        const grouped = new Map();
        reactions.forEach(reaction => {
          const current = grouped.get(reaction.reaction) || { count: 0, own: false, ids: [] };
          current.count += 1;
          current.own ||= reaction.actor_user_id === currentUser.id;
          current.ids.push(reaction.id);
          grouped.set(reaction.reaction, current);
        });
        grouped.forEach((value, reaction) => {
          const chip = document.createElement("button");
          chip.type = "button";
          chip.className = "message-reaction" + (value.own ? " active" : "");
          chip.innerHTML = '<span class="material-symbols-rounded">' + (icons[reaction] || "add_reaction") + '</span><span>' + value.count + '</span>';
          chip.addEventListener("click", () => value.own
            ? removeReaction(reactions.find(item => item.actor_user_id === currentUser.id && item.reaction === reaction))
            : sendReaction(message, reaction));
          reactionBar.append(chip);
        });
        item.append(reactionBar);
      }
      if (!message.deleted) {
        const actions = document.createElement("div");
        actions.className = "message-actions";
        const reply = document.createElement("button");
        reply.type = "button"; reply.title = "Répondre"; reply.setAttribute("aria-label", "Répondre");
        reply.innerHTML = '<span class="material-symbols-rounded">reply</span>';
        reply.addEventListener("click", () => {
          replyTarget = message;
          $("#reply-preview-text").textContent = "Réponse à : " + (message.localText || "Message");
          $("#reply-preview").hidden = false;
          $("#message-input").focus();
        });
        actions.append(reply);
        const react = document.createElement("button");
        react.type = "button"; react.title = "Réagir"; react.setAttribute("aria-label", "Réagir");
        react.innerHTML = '<span class="material-symbols-rounded">add_reaction</span>';
        react.addEventListener("click", () => showReactionPicker(message, item));
        actions.append(react);
        if (message.sender_user_id === currentUser.id) {
          if (!message.attachment_ids?.length) {
            const edit = document.createElement("button");
            edit.type = "button"; edit.title = "Modifier"; edit.setAttribute("aria-label", "Modifier");
            edit.innerHTML = '<span class="material-symbols-rounded">edit</span>';
            edit.addEventListener("click", () => editMessage(message));
            actions.append(edit);
          }
          const remove = document.createElement("button");
          remove.type = "button"; remove.title = "Supprimer"; remove.setAttribute("aria-label", "Supprimer");
          remove.innerHTML = '<span class="material-symbols-rounded">delete</span>';
          remove.addEventListener("click", () => deleteMessage(message));
          actions.append(remove);
        }
        item.append(actions);
      }
      list.append(item);
    }
    if (wasNearBottom) list.scrollTop = list.scrollHeight;
  }

  async function loadConversationMessages(conversation) {
    if (!cryptoClient || !conversation || selectedConversation?.id !== conversation.id) return;
    if (loadingMessages) {
      // Queue only a different conversation. Re-polling the currently loading
      // chat should not create an endless chain of back-to-back requests.
      if (loadingConversationId !== conversation.id) queuedMessageConversation = conversation;
      return;
    }
    loadingMessages = true;
    loadingConversationId = conversation.id;
    const input = $("#message-input");
    const send = $("#composer-send");
    send.disabled = true;
    try {
      let [messages, reactions, syncMessages] = await Promise.all([
        request("/api/conversations/" + encodeURIComponent(conversation.id) + "/messages"),
        request("/api/conversations/" + encodeURIComponent(conversation.id) + "/reactions"),
        loadMlsSyncMessages(conversation.id),
      ]);
      let events = [
        ...mergeConversationMessages(messages, syncMessages).map(message => ({ ...message, eventType: "message" })),
        ...reactions.map(reaction => ({ ...reaction, eventType: "reaction" })),
      ].sort((a, b) => {
        const difference = new Date(a.created_at) - new Date(b.created_at);
        return difference || String(a.id).localeCompare(String(b.id));
      });
      let hasGroup = await processConversationEvents(conversation, events);
      const ownMembership = (conversation.members || []).find(member => member.user_id === currentUser.id);
      if (!hasGroup && ownMembership?.role !== "owner") {
        // KeyPackages expire server-side after seven days. A long-lived session
        // must publish a fresh one before asking an existing member to invite it.
        await refreshDeviceKeyPackage(false);
        // The server may have recorded an older Welcome as sent before this
        // device actually processed it. Re-arm delivery when this device is
        // still missing its local MLS state.
        await request("/api/conversations/" + encodeURIComponent(conversation.id) + "/device-joins/request", {
          method: "POST", body: JSON.stringify({}),
        });
      }
      let shouldReload = false;
      if (messages.length === 0) {
        const ownMembership = (conversation.members || []).find(member => member.user_id === currentUser.id);
        if (ownMembership?.role === "owner") {
          $("#crypto-status").hidden = false;
          if (!hasGroup) {
            $("#crypto-status").textContent = "Préparation de la conversation chiffrée…";
            await cryptoClient.createGroup(conversation.id);
            hasGroup = true;
          }
          if (!joinedDeviceConversations.has(conversation.id)) {
            await request("/api/conversations/" + encodeURIComponent(conversation.id) + "/devices/self", {
              method: "POST", body: JSON.stringify({}),
            });
            joinedDeviceConversations.add(conversation.id);
          }
          $("#crypto-status").textContent = "Sécurisation de la conversation en cours…";
          if (await invitePendingDevices(conversation)) shouldReload = true;
        }
      } else if (hasGroup) {
        if (!joinedDeviceConversations.has(conversation.id)) {
          await request("/api/conversations/" + encodeURIComponent(conversation.id) + "/devices/self", {
            method: "POST", body: JSON.stringify({}),
          });
          joinedDeviceConversations.add(conversation.id);
        }
        if (await invitePendingDevices(conversation)) shouldReload = true;
      }
      if (shouldReload) {
        [messages, reactions, syncMessages] = await Promise.all([
          request("/api/conversations/" + encodeURIComponent(conversation.id) + "/messages"),
          request("/api/conversations/" + encodeURIComponent(conversation.id) + "/reactions"),
          loadMlsSyncMessages(conversation.id, true),
        ]);
        events = [
          ...mergeConversationMessages(messages, syncMessages).map(message => ({ ...message, eventType: "message" })),
          ...reactions.map(reaction => ({ ...reaction, eventType: "reaction" })),
        ].sort((a, b) => {
          const difference = new Date(a.created_at) - new Date(b.created_at);
          return difference || String(a.id).localeCompare(String(b.id));
        });
        hasGroup = await processConversationEvents(conversation, events);
      }
      // An initialized MLS group is ready even before its first message exists.
      // Requiring messages.length > 0 deadlocked brand-new direct conversations:
      // the composer stayed disabled, so nobody could send the first application message.
      const groupReady = hasGroup;
      if (selectedConversation?.id !== conversation.id) return;
      if (!groupReady) {
        $("#crypto-status").hidden = false;
        const cryptoError = conversationCryptoErrors.get(conversation.id);
        $("#crypto-status").textContent = cryptoError
          ? "Reprise de la sécurisation de la conversation… " + cryptoError
          : "Sécurisation de la conversation en cours…";
      } else {
        conversationCryptoErrors.delete(conversation.id);
        $("#crypto-status").hidden = true;
      }
      reactionsByMessage = new Map();
      for (const reaction of reactions) {
        const plaintext = await cryptoClient.loadLocalMessage(reaction.id);
        if (!plaintext) continue;
        try {
          const parsed = JSON.parse(plaintext);
          if (parsed.type !== "reaction" || parsed.message_id !== reaction.message_id || !["like", "heart", "laugh", "celebrate", "surprised"].includes(parsed.reaction)) continue;
          const entries = reactionsByMessage.get(reaction.message_id) || [];
          entries.push({ ...reaction, reaction: parsed.reaction });
          reactionsByMessage.set(reaction.message_id, entries);
        } catch {}
      }
      for (const message of messages) {
        if (message.deleted) continue;
        try {
          const envelope = cryptoClient.unwrapEnvelope(message.envelope);
          if (envelope.kind !== "application") continue;
          if (message.sender_device_id === cryptoClient.deviceId) {
            message.localText = await cryptoClient.loadLocalMessage(message.id);
          } else {
            message.localText = await cryptoClient.loadLocalMessage(message.id);
          }
        } catch {}
      }
      if (selectedConversation?.id !== conversation.id) return;
      const snapshot = JSON.stringify({
        messages: messages.map(message => [message.id, message.edited_at, message.deleted, message.localText, message.reply_to_message_id]),
        reactions: reactions.map(reaction => [reaction.id, reaction.message_id, reaction.created_at, reaction.deleted_at]),
      });
      if (renderedMessageSnapshot.get(conversation.id) !== snapshot) {
        renderMessageList(conversation, messages);
        renderedMessageSnapshot.set(conversation.id, snapshot);
      }
      input.disabled = !groupReady;
      send.disabled = !groupReady;
      $("#attach-button").disabled = !groupReady;
    } catch (error) {
      console.error("Échec du chargement de la conversation " + conversation.id, error);
      if (selectedConversation?.id === conversation.id) {
        $("#crypto-status").hidden = false;
        $("#crypto-status").textContent = "Impossible de charger cette conversation : " + readableError(error, "La synchronisation sécurisée a échoué. Réessayez dans un instant.");
        send.disabled = true;
        $("#attach-button").disabled = true;
      }
    } finally {
      loadingMessages = false;
      loadingConversationId = null;
      const queued = queuedMessageConversation;
      queuedMessageConversation = null;
      if (queued && selectedConversation?.id === queued.id) {
        void loadConversationMessages(queued);
      }
    }
  }

  async function sendReaction(message, reaction) {
    const conversation = selectedConversation;
    const client = cryptoClient;
    try {
      const id = crypto.randomUUID();
      const plaintext = new TextEncoder().encode(JSON.stringify({ type: "reaction", message_id: message.id, reaction }));
      const encrypted = await client.encryptMessage(conversation.id, plaintext, id);
      const envelope = client.wrapEnvelope("reaction", encrypted);
      const result = await request("/api/messages/" + encodeURIComponent(message.id) + "/reactions", {
        method: "POST",
        body: JSON.stringify({ id, device_id: client.deviceId, envelope: client.encodeEnvelope(envelope) }),
      });
      await client.markProcessed(conversation.id, result.id + ":reaction");
      await loadConversationMessages(conversation);
    } catch (error) {
      if (selectedConversation?.id === conversation.id) {
        $("#crypto-status").hidden = false;
        $("#crypto-status").textContent = "Réaction impossible : " + readableError(error);
      }
    }
  }

  async function removeReaction(reaction) {
    if (!reaction) return;
    const conversation = selectedConversation;
    try {
      await request("/api/reactions/" + encodeURIComponent(reaction.id), { method: "DELETE", body: JSON.stringify({}) });
      await loadConversationMessages(conversation);
    } catch (error) {
      if (selectedConversation?.id === conversation.id) {
        $("#crypto-status").hidden = false;
        $("#crypto-status").textContent = "Suppression de la réaction impossible : " + readableError(error);
      }
    }
  }

  function showReactionPicker(message, item) {
    const existing = item.querySelector(".reaction-picker");
    if (existing) { existing.remove(); return; }
    const picker = document.createElement("div");
    picker.className = "reaction-picker";
    const choices = [
      ["like", "thumb_up"], ["heart", "favorite"], ["laugh", "sentiment_very_satisfied"],
      ["celebrate", "celebration"], ["surprised", "sentiment_surprised"],
    ];
    choices.forEach(([reaction, icon]) => {
      const button = document.createElement("button");
      button.type = "button"; button.title = reaction;
      button.innerHTML = '<span class="material-symbols-rounded">' + icon + '</span>';
      button.addEventListener("click", () => { picker.remove(); sendReaction(message, reaction); });
      picker.append(button);
    });
    item.append(picker);
  }

  async function editMessage(message) {
    const updated = window.prompt("Modifier le message", message.localText || "");
    if (updated == null || updated.trim() === "" || updated === message.localText) return;
    const conversation = selectedConversation;
    const client = cryptoClient;
    let serverUpdated = false;
    try {
      const encrypted = await client.encryptMessage(
        conversation.id,
        new TextEncoder().encode(updated),
        message.id,
      );
      await request("/api/messages/" + encodeURIComponent(message.id), {
        method: "PATCH",
        body: JSON.stringify({
          protocol_version: 1,
          envelope: client.encodeEnvelope(client.wrapEnvelope("application", encrypted)),
        }),
      });
      serverUpdated = true;
      const latest = await request("/api/conversations/" + encodeURIComponent(conversation.id) + "/messages");
      const changed = latest.find(item => item.id === message.id);
      if (changed) await client.markProcessed(conversation.id, messageVersionKey(changed));
      await loadConversationMessages(conversation);
    } catch (error) {
      if (!serverUpdated) {
        try { await client.saveLocalMessage(message.id, message.localText || ""); } catch {}
      }
      if (selectedConversation?.id === conversation.id) {
        $("#crypto-status").hidden = false;
        $("#crypto-status").textContent = serverUpdated
          ? "Message modifié, mais l’actualisation de la conversation a échoué : " + readableError(error)
          : "Modification impossible : " + readableError(error);
        if (serverUpdated) void loadConversationMessages(conversation);
      } else {
        console.error("Échec de l’actualisation du message " + message.id, error);
      }
    }
  }

  async function deleteMessage(message) {
    if (!window.confirm("Supprimer définitivement ce message pour tous les membres ?")) return;
    const conversation = selectedConversation;
    try {
      await request("/api/messages/" + encodeURIComponent(message.id), { method: "DELETE", body: JSON.stringify({}) });
      if (selectedConversation?.id === conversation.id) {
        replyTarget = replyTarget?.id === message.id ? null : replyTarget;
        if (!replyTarget) $("#reply-preview").hidden = true;
        await loadConversationMessages(conversation);
      }
    } catch (error) {
      if (selectedConversation?.id === conversation.id) {
        $("#crypto-status").hidden = false;
        $("#crypto-status").textContent = "Suppression impossible : " + readableError(error);
      } else {
        console.error("Échec de la suppression du message " + message.id, error);
      }
    }
  }

  function attachmentIv(prefix, index) {
    const iv = new Uint8Array(12);
    iv.set(prefix, 0);
    new DataView(iv.buffer).setUint32(8, index, false);
    return iv;
  }

  function attachmentAad(conversationId, attachmentId, index, count, size) {
    return new TextEncoder().encode([conversationId, attachmentId, index, count, size].join(":"));
  }

  async function uploadEncryptedAttachment(file) {
    if (!cryptoClient || !selectedConversation) return;
    const conversation = selectedConversation;
    const client = cryptoClient;
    const replyToMessageId = replyTarget?.id || null;
    const attachButton = $("#attach-button");
    const sendButton = $("#composer-send");
    attachButton.disabled = true;
    sendButton.disabled = true;
    let uploadId = null;
    let messageSent = false;
    try {
      if (!(await client.hasGroup(conversation.id))) throw new Error("Cette conversation n’est pas encore prête sur cet appareil.");
      const config = await request("/api/attachments/config");
      if (!file.size || file.size > config.max_file_bytes) {
        throw new Error("Le fichier doit peser au maximum 500 Mo.");
      }
      const plainChunkSize = config.chunk_size - config.gcm_tag_bytes;
      const chunkCount = Math.ceil(file.size / plainChunkSize);
      const encryptedSize = file.size + chunkCount * config.gcm_tag_bytes;
      const keyBytes = crypto.getRandomValues(new Uint8Array(32));
      const noncePrefix = crypto.getRandomValues(new Uint8Array(8));
      const key = await crypto.subtle.importKey("raw", keyBytes, { name: "AES-GCM" }, false, ["encrypt"]);
      const upload = await request("/api/attachments/uploads", {
        method: "POST",
        body: JSON.stringify({
          conversation_id: conversation.id,
          device_id: client.deviceId,
          size_bytes: encryptedSize,
          sha256: null,
        }),
      });
      uploadId = upload.id;
      if (upload.chunk_size !== config.chunk_size || upload.chunk_count !== chunkCount) {
        throw new Error("La configuration de transfert a changé. Réessayez.");
      }
      for (let index = 0; index < chunkCount; index++) {
        const start = index * plainChunkSize;
        const end = Math.min(file.size, start + plainChunkSize);
        const plaintext = await file.slice(start, end).arrayBuffer();
        const ciphertext = new Uint8Array(await crypto.subtle.encrypt({
          name: "AES-GCM",
          iv: attachmentIv(noncePrefix, index),
          additionalData: attachmentAad(conversation.id, upload.id, index, chunkCount, file.size),
        }, key, plaintext));
        const response = await fetch("/api/attachments/uploads/" + encodeURIComponent(upload.id) + "/chunks/" + index, {
          method: "PUT",
          credentials: "same-origin",
          headers: { "Content-Type": "application/octet-stream" },
          body: ciphertext,
        });
        if (!response.ok) {
          let data = {};
          try { data = await response.json(); } catch {}
          const error = new Error(data.error || "Échec du transfert d’un bloc.");
          error.status = response.status;
          throw error;
        }
        if (selectedConversation?.id === conversation.id) {
          $("#crypto-status").hidden = false;
          $("#crypto-status").textContent = "Transfert chiffré : " + Math.round((index + 1) / chunkCount * 100) + "%";
        }
      }
      await request("/api/attachments/uploads/" + encodeURIComponent(upload.id), {
        method: "POST", body: JSON.stringify({}),
      });
      const metadata = {
        type: "attachment",
        attachment_id: upload.id,
        conversation_id: conversation.id,
        key: client.encodeEnvelope(keyBytes),
        nonce_prefix: client.encodeEnvelope(noncePrefix),
        file_name: file.name,
        mime_type: file.type || "application/octet-stream",
        plaintext_size: file.size,
        plaintext_chunk_size: plainChunkSize,
        chunk_size: config.chunk_size,
        chunk_count: chunkCount,
      };
      const messageId = crypto.randomUUID();
      const encrypted = await client.encryptMessage(
        conversation.id,
        new TextEncoder().encode(JSON.stringify(metadata)),
        messageId,
      );
      const envelope = client.wrapEnvelope("application", encrypted);
      const result = await request("/api/conversations/" + encodeURIComponent(conversation.id) + "/messages", {
        method: "POST",
        body: JSON.stringify({
          id: messageId,
          device_id: client.deviceId,
          protocol_version: 1,
          envelope: client.encodeEnvelope(envelope),
          reply_to_message_id: replyToMessageId,
          attachment_ids: [upload.id],
        }),
      });
      messageSent = true;
      try { await client.markProcessed(conversation.id, messageVersionKey(result)); }
      catch (stateError) { console.error("Pièce jointe envoyée, mais l’accusé local n’a pas été enregistré.", stateError); }
      if (selectedConversation?.id === conversation.id) {
        if (replyTarget?.id === replyToMessageId) {
          replyTarget = null;
          $("#reply-preview").hidden = true;
        }
        $("#crypto-status").hidden = true;
        await loadConversationMessages(conversation);
      }
    } catch (error) {
      if (uploadId && !messageSent) {
        try { await request("/api/attachments/" + encodeURIComponent(uploadId), { method: "DELETE", body: JSON.stringify({}) }); } catch {}
      }
      if (selectedConversation?.id === conversation.id) {
        $("#crypto-status").hidden = false;
        $("#crypto-status").textContent = "Transfert impossible : " + readableError(error);
      } else {
        console.error("Échec du transfert dans la conversation " + conversation.id, error);
      }
    } finally {
      $("#attachment-input").value = "";
      if (selectedConversation?.id === conversation.id) {
        let groupReady = false;
        if (!loadingMessages) {
          try { groupReady = await client.hasGroup(conversation.id); } catch {}
        }
        attachButton.disabled = !groupReady;
        sendButton.disabled = !groupReady;
      }
    }
  }

  async function downloadEncryptedAttachment(message, metadata) {
    if (!message.attachment_ids?.includes(metadata.attachment_id) || metadata.conversation_id !== selectedConversation?.id) {
      throw new Error("Cette pièce jointe n’est pas liée à ce message.");
    }
    if (!Number.isInteger(metadata.plaintext_size) || metadata.plaintext_size < 1 || metadata.plaintext_size > 500_000_000 || !Number.isInteger(metadata.chunk_count) || metadata.chunk_count < 1 || metadata.chunk_count > 125) throw new Error("Métadonnées de fichier invalides.");
    const keyBytes = cryptoClient.decodeBundle(metadata.key);
    const noncePrefix = cryptoClient.decodeBundle(metadata.nonce_prefix);
    if (keyBytes.length !== 32 || noncePrefix.length !== 8) throw new Error("Clé de fichier invalide.");
    const key = await crypto.subtle.importKey("raw", keyBytes, { name: "AES-GCM" }, false, ["decrypt"]);
    const chunks = [];
    let total = 0;
    for (let index = 0; index < metadata.chunk_count; index++) {
      const response = await fetch("/api/attachments/" + encodeURIComponent(metadata.attachment_id) + "/chunks/" + index, {
        credentials: "same-origin",
        cache: "no-store",
      });
      if (!response.ok) throw new Error("Impossible de récupérer le bloc " + (index + 1) + ".");
      const ciphertext = await response.arrayBuffer();
      const plaintext = await crypto.subtle.decrypt({
        name: "AES-GCM",
        iv: attachmentIv(noncePrefix, index),
        additionalData: attachmentAad(metadata.conversation_id, metadata.attachment_id, index, metadata.chunk_count, metadata.plaintext_size),
      }, key, ciphertext);
      chunks.push(plaintext);
      total += plaintext.byteLength;
      if (selectedConversation?.id === metadata.conversation_id) {
        $("#crypto-status").hidden = false;
        $("#crypto-status").textContent = "Déchiffrement du fichier : " + Math.round((index + 1) / metadata.chunk_count * 100) + "%";
      }
    }
    if (total !== metadata.plaintext_size) throw new Error("La taille du fichier déchiffré est incorrecte.");
    const blob = new Blob(chunks, { type: metadata.mime_type || "application/octet-stream" });
    const url = URL.createObjectURL(blob);
    const link = document.createElement("a");
    link.href = url;
    link.download = metadata.file_name || "fichier";
    document.body.append(link);
    link.click();
    link.remove();
    setTimeout(() => URL.revokeObjectURL(url), 60_000);
    if (selectedConversation?.id === metadata.conversation_id) $("#crypto-status").hidden = true;
  }

  async function sendChatMessage() {
    if (!cryptoClient || !selectedConversation) return;
    const conversation = selectedConversation;
    const client = cryptoClient;
    const input = $("#message-input");
    const send = $("#composer-send");
    const text = input.value.trim();
    if (!text) return;
    const replyToMessageId = replyTarget?.id || null;
    const bytes = new TextEncoder().encode(text);
    if (bytes.length > 1024 * 1024) {
      $("#crypto-status").hidden = false;
      $("#crypto-status").textContent = "Ce message dépasse la taille maximale autorisée.";
      return;
    }
    send.disabled = true;
    try {
      if (!(await client.hasGroup(conversation.id))) {
        throw new Error("Cette conversation n’est pas encore prête sur cet appareil.");
      }
      const id = crypto.randomUUID();
      const encrypted = await client.encryptMessage(conversation.id, bytes, id);
      const envelope = client.wrapEnvelope("application", encrypted);
      const result = await request("/api/conversations/" + encodeURIComponent(conversation.id) + "/messages", {
        method: "POST",
        body: JSON.stringify({
          id,
          device_id: client.deviceId,
          protocol_version: 1,
          envelope: client.encodeEnvelope(envelope),
          reply_to_message_id: replyToMessageId,
          attachment_ids: [],
        }),
      });
      try { await client.markProcessed(conversation.id, messageVersionKey(result)); }
      catch (stateError) { console.error("Message envoyé, mais l’accusé local n’a pas été enregistré.", stateError); }
      if (conversationDrafts.get(conversation.id)?.trim() === text) conversationDrafts.delete(conversation.id);
      if (selectedConversation?.id === conversation.id) {
        if (input.value.trim() === text) input.value = "";
        if (replyTarget?.id === replyToMessageId) {
          replyTarget = null;
          $("#reply-preview").hidden = true;
        }
        await loadConversationMessages(conversation);
      }
    } catch (error) {
      if (selectedConversation?.id === conversation.id) {
        $("#crypto-status").hidden = false;
        $("#crypto-status").textContent = "Envoi impossible : " + readableError(error);
      } else {
        console.error("Échec de l’envoi dans la conversation " + conversation.id, error);
      }
    } finally {
      if (selectedConversation?.id === conversation.id) {
        let groupReady = false;
        if (!loadingMessages) {
          try { groupReady = await client.hasGroup(conversation.id); } catch {}
        }
        send.disabled = !groupReady;
        $("#attach-button").disabled = !groupReady;
      }
    }
  }

  async function createConversationFromSelection() {
    if (!cryptoClient || selectedMembers.length === 0) return;
    const button = $("#start-conversation");
    const error = $("#create-error");
    button.disabled = true;
    error.textContent = "Création de la conversation…";
    try {
      const groupName = selectedMembers.length > 1 ? $("#group-name").value.trim() : "";
      if (selectedMembers.length > 1 && (!groupName || groupName.length > 48)) throw new Error("Saisissez un nom de groupe (1 à 48 caractères).");
      let conversation;
      if (selectedMembers.length === 1) {
        conversation = await request("/api/conversations/direct", {
          method: "POST",
          body: JSON.stringify({ username: selectedMembers[0] }),
        });
      } else {
        conversation = await request("/api/conversations/group", {
          method: "POST",
          body: JSON.stringify({ members: selectedMembers, device_id: cryptoClient.deviceId }),
        });
        conversation.name = groupName;
        await cryptoClient.saveLocalMessage("group-name:" + conversation.id, groupName);
        // A group invite is delivered as an encrypted card in a private DM.
        // The recipient is not added to the group until they explicitly accept.
        for (const username of selectedMembers) {
          error.textContent = "Préparation de l’invitation privée pour " + username + "…";
          const invitation = await request("/api/conversations/" + encodeURIComponent(conversation.id) + "/invites", {
            method: "POST", body: JSON.stringify({ username }),
          });
          const direct = await request("/api/conversations/direct", {
            method: "POST", body: JSON.stringify({ username }),
          });
          await ensurePrivateConversationReady(direct);
          const messageId = crypto.randomUUID();
          const invitationCard = {
            type: "lauwk_group_invitation",
            invitation_id: invitation.id,
            group_id: conversation.id,
            group_name: groupName,
            inviter: currentUser.username,
          };
          const encrypted = await cryptoClient.encryptMessage(
            direct.id, new TextEncoder().encode(JSON.stringify(invitationCard)), messageId
          );
          const sent = await sendProtocolEnvelope(direct.id, "application", encrypted, null, messageId);
          await cryptoClient.saveLocalMessage(sent.id, JSON.stringify(invitationCard));
          const directIndex = conversations.findIndex(item => item.id === direct.id);
          if (directIndex >= 0) conversations[directIndex] = direct;
          else conversations.unshift(direct);
        }
      }
      const existing = conversations.findIndex(item => item.id === conversation.id);
      if (existing >= 0) conversations[existing] = conversation;
      else conversations.unshift(conversation);
      renderConversationList();
      createDialog.close();
      openConversation(conversation);
    } catch (err) {
      error.textContent = readableError(err);
    } finally {
      button.disabled = false;
    }
  }

  function openConversation(conversation) {
    if (selectedConversation && selectedConversation.id !== conversation.id) {
      conversationDrafts.set(selectedConversation.id, $("#message-input").value);
    }
    selectedConversation = conversation;
    $("#message-input").value = conversationDrafts.get(conversation.id) || "";
    replyTarget = null;
    $("#reply-preview").hidden = true;
    $("#message-list").replaceChildren();
    renderedMessageSnapshot.delete(conversation.id);
    $("#crypto-status").hidden = false;
    $("#crypto-status").textContent = "Chargement de la conversation…";
    $("#message-input").disabled = true;
    $("#composer-send").disabled = true;
    $("#attach-button").disabled = true;
    $("#chat-title").textContent = conversationTitle(conversation);
    $("#chat-subtitle").textContent = conversation.kind === "group"
      ? (conversation.members?.length || 0) + " membres"
      : "Conversation privée";
    const peer = conversation.kind === "direct"
      ? (conversation.members || []).find(member => member.user_id !== currentUser?.id)
      : null;
    renderConversationAvatar($("#chat-avatar"), peer, conversationTitle(conversation));
    $("#chat-header").hidden = false;
    $("#chat-empty").hidden = true;
    $("#message-area").hidden = false;
    $("#composer").hidden = false;
    $("#page-discussions").classList.add("chat-open");
    $$(".conversation-item").forEach(item => {
      item.classList.toggle("selected", item.dataset.conversationId === conversation.id);
    });
    if (messagePollTimer) clearInterval(messagePollTimer);
    messagePollTimer = null;
    loadConversationMessages(conversation);
  }

  async function sendCallSignal(kind, payload) {
    if (!activeCall) return;
    await request("/api/calls/" + encodeURIComponent(activeCall.id) + "/signals", {
      method: "POST", body: JSON.stringify({ kind, payload })
    });
  }

  async function prepareCallPeer(initiator) {
    if (!navigator.mediaDevices?.getUserMedia || !window.RTCPeerConnection) {
      throw new Error("Les appels WebRTC ne sont pas pris en charge par ce navigateur.");
    }
    localCallStream = await navigator.mediaDevices.getUserMedia({ audio: true, video: false });
    const iceConfig = await request("/api/calls/ice-servers");
    callConnection = new RTCPeerConnection({ iceServers: iceConfig.ice_servers });
    if (!iceConfig.turn_configured) {
      $("#call-dialog-status").textContent = "Connexion directe en cours — le relais TURN n’est pas configuré sur le serveur.";
    }
    localCallStream.getTracks().forEach(track => callConnection.addTrack(track, localCallStream));
    callConnection.ontrack = event => {
      $("#remote-audio").srcObject = event.streams[0];
      $("#call-dialog-status").textContent = "Appel connecté.";
    };
    callConnection.onicecandidate = event => {
      if (event.candidate) sendCallSignal("ice", event.candidate.toJSON()).catch(error => {
        $("#call-dialog-status").textContent = readableError(error);
      });
    };
    callConnection.onconnectionstatechange = () => {
      if (callConnection && ["failed", "disconnected"].includes(callConnection.connectionState)) {
        $("#call-dialog-status").textContent = "Connexion interrompue.";
      }
    };
    if (initiator) {
      const offer = await callConnection.createOffer();
      await callConnection.setLocalDescription(offer);
      await sendCallSignal("offer", callConnection.localDescription.toJSON());
    }
  }

  async function pollCallSignals() {
    if (!activeCall || !callConnection) return;
    try {
      const batch = await request("/api/calls/" + encodeURIComponent(activeCall.id) + "/signals?after=" + callSignalCursor);
      if (["ended", "missed", "declined"].includes(batch.status)) {
        $("#call-dialog-status").textContent = batch.status === "missed" ? "Appel manqué." : "Appel terminé.";
        await teardownCall(false);
        return;
      }
      for (const signal of batch.signals) {
        callSignalCursor = Math.max(callSignalCursor, signal.id);
        if (signal.kind === "offer" && !activeCall.initiator) {
          await callConnection.setRemoteDescription(signal.payload);
          for (const candidate of pendingIceCandidates.splice(0)) await callConnection.addIceCandidate(candidate);
          const answer = await callConnection.createAnswer();
          await callConnection.setLocalDescription(answer);
          await sendCallSignal("answer", callConnection.localDescription.toJSON());
        } else if (signal.kind === "answer" && activeCall.initiator) {
          await callConnection.setRemoteDescription(signal.payload);
          for (const candidate of pendingIceCandidates.splice(0)) await callConnection.addIceCandidate(candidate);
        } else if (signal.kind === "ice" && signal.payload) {
          if (callConnection.remoteDescription) { try { await callConnection.addIceCandidate(signal.payload); } catch {} }
          else pendingIceCandidates.push(signal.payload);
        }
      }
    } catch (error) {
      $("#call-dialog-status").textContent = readableError(error);
    }
  }

  function beginCallSignalPolling() {
    if (callSignalTimer) clearInterval(callSignalTimer);
    callSignalTimer = setInterval(pollCallSignals, 900);
  }

  async function startCall() {
    if (!selectedConversation || selectedConversation.kind !== "direct") {
      openSettingsDialog("Appel indisponible", "Les appels sont disponibles dans les conversations individuelles.");
      return;
    }
    if (activeCall) return;
    const button = $("#call-button");
    button.disabled = true;
    try {
      const created = await request("/api/calls", {
        method: "POST",
        body: JSON.stringify({ conversation_id: selectedConversation.id, call_type: "audio" })
      });
      activeCall = { ...created, initiator: true };
      callSignalCursor = 0;
      $("#call-dialog-title").textContent = conversationTitle(selectedConversation);
      $("#call-dialog-status").textContent = "Appel en cours…";
      $("#accept-call-button").hidden = true;
      $("#hangup-call-button").hidden = false;
      $("#call-dialog").showModal();
      await prepareCallPeer(true);
      beginCallSignalPolling();
    } catch (error) {
      await teardownCall(true);
      openSettingsDialog("Impossible de lancer l’appel", readableError(error));
    } finally { button.disabled = false; }
  }

  async function pollIncomingCalls() {
    if (!currentUser || activeCall || pendingIncomingCall) return;
    try {
      const incoming = await request("/api/calls/incoming");
      if (!incoming.length) return;
      pendingIncomingCall = incoming[0];
      $("#call-dialog-title").textContent = pendingIncomingCall.caller_username;
      $("#call-dialog-status").textContent = "Appel audio entrant.";
      $("#accept-call-button").hidden = false;
      $("#hangup-call-button").hidden = true;
      $("#call-dialog").showModal();
    } catch {}
  }

  async function acceptIncomingCall() {
    if (!pendingIncomingCall) return;
    const incoming = pendingIncomingCall;
    pendingIncomingCall = null;
    activeCall = { id: incoming.id, conversation_id: incoming.conversation_id, call_type: incoming.call_type, initiator: false };
    callSignalCursor = 0;
    pendingIceCandidates = [];
    $("#accept-call-button").hidden = true;
    $("#hangup-call-button").hidden = false;
    $("#call-dialog-status").textContent = "Connexion à l’appel…";
    try {
      await request("/api/calls/" + encodeURIComponent(activeCall.id) + "/answer", { method: "POST", body: JSON.stringify({}) });
      await prepareCallPeer(false);
      beginCallSignalPolling();
    } catch (error) {
      $("#call-dialog-status").textContent = readableError(error);
      await teardownCall(true);
    }
  }

  async function teardownCall(notifyServer = true) {
    const call = activeCall || pendingIncomingCall;
    activeCall = null;
    pendingIncomingCall = null;
    if (callSignalTimer) clearInterval(callSignalTimer);
    callSignalTimer = null;
    pendingIceCandidates = [];
    if (callConnection) { callConnection.ontrack = null; callConnection.onicecandidate = null; callConnection.close(); }
    callConnection = null;
    if (localCallStream) localCallStream.getTracks().forEach(track => track.stop());
    localCallStream = null;
    $("#remote-audio").srcObject = null;
    $("#call-dialog").close();
    if (call && notifyServer) {
      try { await request("/api/calls/" + encodeURIComponent(call.id) + "/end", { method: "POST", body: JSON.stringify({}) }); } catch {}
    }
    if (activePage === "calls") loadCallHistory();
  }

  async function loadCallHistory() {
    const container = $("#call-history");
    if (!container || !currentUser) return;
    container.replaceChildren();
    try {
      const calls = await request("/api/calls/recent");
      if (!calls.length) {
        const empty = document.createElement("p");
        empty.textContent = "Aucun appel pour le moment.";
        container.append(empty);
        return;
      }
      calls.forEach(call => {
        const row = document.createElement("article");
        row.className = "call-history-item";
        const icon = document.createElement("span");
        icon.className = "material-symbols-rounded";
        icon.textContent = call.direction === "outgoing" ? "call_made" : "call_received";
        const details = document.createElement("div");
        const title = document.createElement("strong");
        title.textContent = call.peer_username;
        const meta = document.createElement("span");
        const date = new Date(call.created_at);
        const status = call.status === "missed" ? "Manqué" : call.status === "ended" ? "Terminé" : call.status === "active" ? "En cours" : "Sans réponse";
        meta.textContent = status + " · " + (Number.isNaN(date.getTime()) ? "" : date.toLocaleString("fr-FR"));
        details.append(title, meta);
        row.append(icon, details);
        container.append(row);
      });
    } catch (error) {
      const message = document.createElement("p");
      message.textContent = readableError(error);
      container.append(message);
    }
  }

  function openCreateDialog() {
    selectedMembers = [];
    $("#group-name").value = "";
    $("#group-name-field").hidden = true;
    renderSelectedMembers();
    $("#member-input").value = "";
    $("#create-error").textContent = "";
    $("#start-conversation").disabled = !cryptoClient || selectedMembers.length === 0;
    createDialog.showModal();
    $("#member-input").focus();
  }

  function renderSelectedMembers() {
    const container = $("#selected-members");
    container.replaceChildren();
    selectedMembers.forEach(username => {
      const chip = document.createElement("span");
      chip.className = "member-chip";
      const label = document.createElement("span");
      label.textContent = username;
      const remove = document.createElement("button");
      remove.type = "button";
      remove.setAttribute("aria-label", "Retirer " + username);
      const icon = document.createElement("span");
      icon.className = "material-symbols-rounded";
      icon.textContent = "close";
      remove.append(icon);
      remove.addEventListener("click", () => {
        selectedMembers = selectedMembers.filter(member => member !== username);
        renderSelectedMembers();
        $("#group-name-field").hidden = selectedMembers.length < 2;
        $("#start-conversation").disabled = !cryptoClient || selectedMembers.length === 0;
      });
      chip.append(label, remove);
      container.append(chip);
    });
  }

  function addMember() {
    const input = $("#member-input");
    const username = input.value.trim().toLowerCase();
    if (!/^[a-z0-9][a-z0-9._-]{1,22}[a-z0-9]$/.test(username)) {
      $("#create-error").textContent = "Saisissez un pseudonyme valide (3 à 24 caractères).";
      input.focus();
      return;
    }
    if (username === currentUser?.username?.toLowerCase()) {
      $("#create-error").textContent = "Vous ne pouvez pas vous ajouter à votre propre discussion.";
      input.focus();
      return;
    }
    if (!selectedMembers.includes(username)) selectedMembers.push(username);
    $("#create-error").textContent = "";
    input.value = "";
    renderSelectedMembers();
    $("#group-name-field").hidden = selectedMembers.length < 2;
    $("#start-conversation").disabled = !cryptoClient || selectedMembers.length === 0;
  }

  function renderProfileAvatar(user) {
    const initial = initials(user.username);
    ["#nav-avatar", "#mobile-avatar", "#profile-avatar"].forEach(selector => {
      const avatar = $(selector);
      avatar.textContent = user.avatar ? "" : initial;
      avatar.style.backgroundImage = user.avatar ? "url('" + user.avatar + "')" : "";
      avatar.setAttribute("aria-label", "Profil de " + user.username);
    });
  }

  async function loadProfile() {
    try {
      const profile = await request("/api/auth/profile");
      currentUser = { ...currentUser, username: profile.username, avatar: profile.avatar, two_factor_enabled: profile.two_factor_enabled };
      $("#twofa-button span").textContent = profile.two_factor_enabled ? "Activée — gérer" : "Application OTP ou clé d’accès.";
      $("#profile-username").textContent = profile.username;
      $("#settings-username").textContent = profile.username;
      renderProfileAvatar(currentUser);
    } catch (error) {
      console.error("Impossible de charger le profil :", error);
    }
  }

  function openProfileEditor() {
    $("#settings-dialog-title").textContent = "Modifier le profil";
    const content = $("#settings-dialog-content");
    content.replaceChildren();
    const form = document.createElement("form");
    form.className = "setting-form";
    const label = document.createElement("label");
    label.textContent = "Pseudonyme";
    const username = document.createElement("input");
    username.value = currentUser.username;
    username.minLength = 3;
    username.maxLength = 24;
    username.required = true;
    username.autocomplete = "username";
    label.append(username);
    const fileLabel = document.createElement("label");
    fileLabel.textContent = "Photo de profil (PNG, JPEG ou WebP · 2 Mo maximum)";
    const file = document.createElement("input");
    file.type = "file";
    file.accept = "image/png,image/jpeg,image/webp";
    fileLabel.append(file);
    const status = document.createElement("p");
    const save = document.createElement("button");
    save.type = "submit";
    save.className = "primary-button";
    save.textContent = "Enregistrer";
    const removeAvatar = document.createElement("button");
    removeAvatar.type = "button";
    removeAvatar.className = "outline-button";
    removeAvatar.textContent = "Supprimer la photo";
    removeAvatar.addEventListener("click", async () => {
      removeAvatar.disabled = true;
      try {
        await request("/api/auth/profile/avatar", { method: "DELETE", body: JSON.stringify({}) });
        currentUser.avatar = null;
        renderProfileAvatar(currentUser);
        status.textContent = "Photo supprimée.";
      } catch (error) { status.textContent = readableError(error); }
      finally { removeAvatar.disabled = false; }
    });
    form.append(label, fileLabel, status, save, removeAvatar);
    content.append(form);
    settingsDialog.showModal();
    form.addEventListener("submit", async event => {
      event.preventDefault();
      save.disabled = true;
      status.textContent = "Enregistrement…";
      try {
        const profile = await request("/api/auth/profile", {
          method: "PATCH", body: JSON.stringify({ username: username.value })
        });
        currentUser.username = profile.username;
        currentUser.avatar = profile.avatar;
        if (file.files[0]) {
          const selected = file.files[0];
          if (selected.size > 2 * 1024 * 1024) throw new Error("L’image doit peser au maximum 2 Mo.");
          const dataUrl = await new Promise((resolve, reject) => {
            const reader = new FileReader();
            reader.onload = () => resolve(reader.result);
            reader.onerror = () => reject(new Error("Lecture de l’image impossible."));
            reader.readAsDataURL(selected);
          });
          await request("/api/auth/profile/avatar", {
            method: "PUT",
            body: JSON.stringify({ content_type: selected.type, data: String(dataUrl).split(",")[1] })
          });
          currentUser.avatar = dataUrl;
        }
        $("#profile-username").textContent = currentUser.username;
        $("#settings-username").textContent = currentUser.username;
        renderProfileAvatar(currentUser);
        status.textContent = "Profil mis à jour.";
        setTimeout(() => settingsDialog.close(), 450);
      } catch (error) { status.textContent = readableError(error); }
      finally { save.disabled = false; }
    });
  }

  function b64urlToBuffer(value) {
    const base64 = value.replace(/-/g, "+").replace(/_/g, "/");
    const padded = base64 + "=".repeat((4 - base64.length % 4) % 4);
    const binary = atob(padded);
    return Uint8Array.from(binary, char => char.charCodeAt(0));
  }

  function bufferToB64url(value) {
    const bytes = new Uint8Array(value);
    let binary = "";
    bytes.forEach(byte => { binary += String.fromCharCode(byte); });
    return btoa(binary).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/g, "");
  }

  function credentialPayload(credential, registration) {
    const response = {
      clientDataJSON: bufferToB64url(credential.response.clientDataJSON)
    };
    if (registration) {
      response.attestationObject = bufferToB64url(credential.response.attestationObject);
      if (credential.response.getTransports) response.transports = credential.response.getTransports();
    } else {
      response.authenticatorData = bufferToB64url(credential.response.authenticatorData);
      response.signature = bufferToB64url(credential.response.signature);
      response.userHandle = credential.response.userHandle ? bufferToB64url(credential.response.userHandle) : null;
    }
    return { id: credential.id, rawId: bufferToB64url(credential.rawId), type: credential.type, response };
  }

  async function createPasskey() {
    if (!window.PublicKeyCredential || !navigator.credentials?.create) throw new Error("Les clés d’accès ne sont pas prises en charge par ce navigateur.");
    const started = await request("/api/auth/passkeys/register/start", { method: "POST", body: JSON.stringify({}) });
    const options = started.options.publicKey;
    options.challenge = b64urlToBuffer(options.challenge);
    options.user.id = b64urlToBuffer(options.user.id);
    (options.excludeCredentials || []).forEach(item => { item.id = b64urlToBuffer(item.id); });
    const credential = await navigator.credentials.create({ publicKey: options });
    if (!credential) throw new Error("Enregistrement annulé.");
    await request("/api/auth/passkeys/register/finish", {
      method: "POST",
      body: JSON.stringify({ challenge_id: started.challenge_id, credential: credentialPayload(credential, true) })
    });
  }

  async function authenticateWithPasskey() {
    if (!window.PublicKeyCredential || !navigator.credentials?.get) throw new Error("Les clés d’accès ne sont pas prises en charge par ce navigateur.");
    const username = $("#login-username").value.trim();
    if (!username) throw new Error("Saisissez d’abord votre pseudonyme.");
    const started = await request("/api/auth/passkeys/auth/start", {
      method: "POST", body: JSON.stringify({ username, ...(pendingLogin ? { login_challenge_id: pendingLogin.challengeId } : {}) })
    });
    const options = started.options.publicKey;
    options.challenge = b64urlToBuffer(options.challenge);
    (options.allowCredentials || []).forEach(item => { item.id = b64urlToBuffer(item.id); });
    const credential = await navigator.credentials.get({ publicKey: options });
    if (!credential) throw new Error("Authentification annulée.");
    const result = await request("/api/auth/passkeys/auth/finish", {
      method: "POST",
      body: JSON.stringify({ challenge_id: started.challenge_id, credential: credentialPayload(credential, false) })
    });
    await showAccount(result.user);
  }

  async function openPasskeysDialog() {
    $("#settings-dialog-title").textContent = "Clés d’accès";
    const content = $("#settings-dialog-content");
    content.replaceChildren();
    const add = document.createElement("button");
    add.type = "button"; add.className = "primary-button"; add.textContent = "Ajouter une clé d’accès";
    const status = document.createElement("p");
    const list = document.createElement("div");
    content.append(add, status, list);
    settingsDialog.showModal();
    async function refresh() {
      list.replaceChildren();
      try {
        const keys = await request("/api/auth/passkeys");
        if (!keys.length) status.textContent = "Aucune clé d’accès enregistrée.";
        else status.textContent = "";
        keys.forEach(key => {
          const row = document.createElement("section"); row.className = "setting-row";
          const label = document.createElement("strong"); label.textContent = key.label || "Clé d’accès";
          const date = document.createElement("span"); date.textContent = new Date(key.created_at).toLocaleString("fr-FR");
          const remove = document.createElement("button"); remove.type = "button"; remove.className = "danger-button"; remove.textContent = "Supprimer";
          remove.addEventListener("click", async () => {
            if (!window.confirm("Supprimer cette clé d’accès ?")) return;
            remove.disabled = true;
            try { await request("/api/auth/passkeys/" + encodeURIComponent(key.id), { method: "DELETE" }); await refresh(); }
            catch (error) { status.textContent = readableError(error); remove.disabled = false; }
          });
          row.append(label, date, remove); list.append(row);
        });
      } catch (error) { status.textContent = readableError(error); }
    }
    add.addEventListener("click", async () => {
      add.disabled = true; status.textContent = "Enregistrement de la clé…";
      try { await createPasskey(); status.textContent = "Clé d’accès ajoutée."; await refresh(); }
      catch (error) { status.textContent = readableError(error); }
      finally { add.disabled = false; }
    });
    await refresh();
  }

  function openSettingsDialog(title, body) {
    $("#settings-dialog-title").textContent = title;
    const content = $("#settings-dialog-content");
    content.replaceChildren();
    const paragraph = document.createElement("p");
    paragraph.textContent = body;
    content.append(paragraph);
    settingsDialog.showModal();
  }

  function applyTheme(theme) {
    const selected = ["dark", "light", "system"].includes(theme) ? theme : "dark";
    const root = document.documentElement;
    if (selected === "light") root.dataset.theme = "light";
    else if (selected === "dark") root.dataset.theme = "dark";
    else delete root.dataset.theme;
    $$(".theme-option").forEach(button => button.classList.toggle("active", button.dataset.theme === selected));
    try { localStorage.setItem("lauwk-theme", selected); } catch {}
  }

  async function logout() {
    const button = $("#logout-button");
    button.disabled = true;
    try {
      await request("/api/auth/logout", { method: "POST", body: JSON.stringify({}) });
      appView.hidden = true;
      authView.hidden = false;
      currentUser = null;
      cryptoClient = null;
      selectedConversation = null;
      conversations = [];
      if (messagePollTimer) clearInterval(messagePollTimer);
      messagePollTimer = null;
      if (conversationPollTimer) clearInterval(conversationPollTimer);
      conversationPollTimer = null;
      if (liveEventSource) liveEventSource.close();
      liveEventSource = null;
      if (incomingCallTimer) clearInterval(incomingCallTimer);
      incomingCallTimer = null;
      await teardownCall(true);
      loginForm.reset();
      registerForm.reset();
      setAuthTab("login");
      showAuthStatus("Vous êtes déconnecté.", true);
    } catch (error) {
      openSettingsDialog("Déconnexion impossible", readableError(error));
    } finally {
      button.disabled = false;
    }
  }

  loginTab.addEventListener("click", () => setAuthTab("login"));
  registerTab.addEventListener("click", () => setAuthTab("register"));
  loginForm.addEventListener("submit", event => { event.preventDefault(); submitAuth(loginForm, "login"); });
  loginSecondFactorForm.addEventListener("submit", event => { event.preventDefault(); verifyLoginSecondFactor(); });
  $("#login-second-factor-back").addEventListener("click", () => {
    pendingLogin = null;
    loginSecondFactorForm.hidden = true;
    $("#login-credentials").hidden = false;
    $("#login-second-factor-code").value = "";
    showAuthStatus("");
  });
  registerForm.addEventListener("submit", event => { event.preventDefault(); submitAuth(registerForm, "register"); });

  $$("[data-page]").forEach(button => button.addEventListener("click", () => showPage(button.dataset.page)));
  $("#create-button").addEventListener("click", openCreateDialog);
  $("#start-conversation").addEventListener("click", createConversationFromSelection);
  $("#close-create-dialog").addEventListener("click", () => createDialog.close());
  createDialog.addEventListener("click", event => {
    if (event.target === createDialog) createDialog.close();
  });
  $("#empty-create").addEventListener("click", openCreateDialog);
  $("#empty-create-main").addEventListener("click", openCreateDialog);
  $("#add-member").addEventListener("click", addMember);
  $("#member-input").addEventListener("keydown", event => {
    if (event.key === "Enter") { event.preventDefault(); addMember(); }
  });
  $("#create-form").addEventListener("submit", event => { event.preventDefault(); createConversationFromSelection(); });
  $("#message-input").addEventListener("input", () => {
    if (selectedConversation) conversationDrafts.set(selectedConversation.id, $("#message-input").value);
  });

  $("#composer").addEventListener("submit", event => { event.preventDefault(); sendChatMessage(); });
  $("#cancel-reply").addEventListener("click", () => { replyTarget = null; $("#reply-preview").hidden = true; });
  $("#conversation-search").addEventListener("input", renderConversationList);
  $$(".list-tab").forEach(button => button.addEventListener("click", () => {
    activeFilter = button.dataset.filter;
    $$(".list-tab").forEach(tab => {
      const selected = tab === button;
      tab.classList.toggle("selected", selected);
      tab.setAttribute("aria-selected", String(selected));
    });
    renderConversationList();
  }));
  $("#back-to-list").addEventListener("click", () => {
    $("#page-discussions").classList.remove("chat-open");
    if (messagePollTimer) clearInterval(messagePollTimer);
    messagePollTimer = null;
  });
  $("#call-button").addEventListener("click", startCall);
  $("#attach-button").addEventListener("click", () => $("#attachment-input").click());
  $("#attachment-input").addEventListener("change", event => {
    const file = event.target.files?.[0];
    if (file) uploadEncryptedAttachment(file);
  });
  $("#accept-call-button").addEventListener("click", acceptIncomingCall);
  $("#hangup-call-button").addEventListener("click", () => teardownCall(true));
  $("#close-call-dialog").addEventListener("click", () => teardownCall(true));
  $("#attach-button").addEventListener("click", () => openSettingsDialog("Pièces jointes", "L’envoi de fichiers jusqu’à 500 Mo sera activé lorsque le chiffrement des pièces jointes et le transfert seront reliés à cette interface."));
  $("#edit-profile-button").addEventListener("click", openProfileEditor);
  $("#edit-avatar-button").addEventListener("click", openProfileEditor);
  $("#passkey-button").addEventListener("click", openPasskeysDialog);
  async function runPasskeyLogin(button) {
    setButtonBusy(button, true, "Vérification de la clé…");
    showAuthStatus("");
    try { await authenticateWithPasskey(); }
    catch (error) { showAuthStatus(readableError(error)); }
    finally { setButtonBusy(button, false); }
  }
  $("#passkey-login-button").addEventListener("click", () => runPasskeyLogin($("#passkey-login-button")));
  $("#login-second-factor-passkey").addEventListener("click", () => runPasskeyLogin($("#login-second-factor-passkey")));
  async function openTwoFactorDialog() {
    $("#settings-dialog-title").textContent = "Authentification à deux facteurs";
    const content = $("#settings-dialog-content");
    content.replaceChildren();
    settingsDialog.showModal();
    const status = document.createElement("p");
    status.textContent = "Chargement…";
    content.append(status);
    try {
      const profile = await request("/api/auth/profile");
      content.replaceChildren();
      const form = document.createElement("form");
      form.className = "setting-form";
      const passwordLabel = document.createElement("label");
      passwordLabel.textContent = "Mot de passe du compte";
      const password = document.createElement("input");
      password.type = "password";
      password.autocomplete = "current-password";
      password.required = true;
      passwordLabel.append(password);
      form.append(passwordLabel);
      if (profile.two_factor_enabled) {
        const codeLabel = document.createElement("label");
        codeLabel.textContent = "Code à six chiffres de votre application";
        const code = document.createElement("input");
        code.inputMode = "numeric"; code.pattern = "[0-9]{6}"; code.maxLength = 6; code.required = true;
        codeLabel.append(code);
        const disable = document.createElement("button");
        disable.type = "submit"; disable.className = "danger-button"; disable.textContent = "Désactiver la double authentification";
        form.append(codeLabel, disable);
        form.addEventListener("submit", async event => {
          event.preventDefault(); disable.disabled = true;
          try {
            await request("/api/auth/2fa/totp/disable", { method: "POST", body: JSON.stringify({ password: password.value, code: code.value }) });
            $("#twofa-button span").textContent = "Application OTP ou clé d’accès.";
            status.textContent = "Double authentification désactivée.";
            form.remove();
          } catch (error) { status.textContent = readableError(error); disable.disabled = false; }
        });
      } else {
        const setup = document.createElement("button");
        setup.type = "button"; setup.className = "primary-button"; setup.textContent = "Générer une clé OTP";
        const qrPanel = document.createElement("section");
        qrPanel.className = "otp-qr-panel";
        qrPanel.hidden = true;
        const qrImage = document.createElement("img");
        qrImage.className = "otp-qr-image";
        qrImage.alt = "QR code pour configurer l’application d’authentification";
        qrImage.width = 256; qrImage.height = 256; qrImage.decoding = "async";
        const qrCaption = document.createElement("p");
        qrCaption.className = "otp-qr-caption";
        qrCaption.textContent = "Scannez ce code avec votre application d’authentification.";
        qrPanel.append(qrImage, qrCaption);

        const secretLabel = document.createElement("label");
        secretLabel.textContent = "Clé secrète (configuration manuelle)";
        const secret = document.createElement("input");
        secret.className = "otp-secret-input";
        secret.readOnly = true; secret.hidden = true;
        secret.autocapitalize = "characters"; secret.spellcheck = false;
        secretLabel.append(secret);

        const codeLabel = document.createElement("label"); codeLabel.textContent = "Code à six chiffres";
        const code = document.createElement("input"); code.inputMode = "numeric"; code.pattern = "[0-9]{6}"; code.maxLength = 6; code.required = true; code.disabled = true;
        const enable = document.createElement("button"); enable.type = "submit"; enable.className = "primary-button"; enable.textContent = "Activer la double authentification"; enable.disabled = true;
        setup.addEventListener("click", async () => {
          setup.disabled = true;
          try {
            const result = await request("/api/auth/2fa/totp/setup", { method: "POST", body: JSON.stringify({ password: password.value }) });
            if (typeof result.qr_svg !== "string" || !result.qr_svg.startsWith("<svg")) {
              throw new Error("Le QR code de configuration n’a pas pu être généré.");
            }
            qrImage.src = "data:image/svg+xml;charset=utf-8," + encodeURIComponent(result.qr_svg);
            secret.hidden = false; secret.value = result.secret;
            qrPanel.hidden = false;
            code.disabled = false; enable.disabled = false;
            status.textContent = "Scannez le QR code, ou saisissez la clé secrète manuellement, puis confirmez avec le code généré.";
            setup.textContent = "Clé générée";
          } catch (error) { status.textContent = readableError(error); setup.disabled = false; }
        });
        form.append(setup, qrPanel, secretLabel, codeLabel, code, enable);
        form.addEventListener("submit", async event => {
          event.preventDefault(); enable.disabled = true;
          try {
            await request("/api/auth/2fa/totp/enable", { method: "POST", body: JSON.stringify({ password: password.value, code: code.value }) });
            $("#twofa-button span").textContent = "Activée — gérer";
            status.textContent = "Double authentification activée. Le code OTP sera demandé à chaque connexion.";
            form.remove();
          } catch (error) { status.textContent = readableError(error); enable.disabled = false; }
        });
      }
      content.append(form, status);
      password.focus();
    } catch (error) { content.replaceChildren(); status.textContent = readableError(error); content.append(status); }
  }
  $("#twofa-button").addEventListener("click", openTwoFactorDialog);
  async function openDevicesDialog() {
    $("#settings-dialog-title").textContent = "Appareils connectés";
    const content = $("#settings-dialog-content");
    content.replaceChildren();
    const status = document.createElement("p");
    status.textContent = "Chargement des appareils…";
    content.append(status);
    settingsDialog.showModal();

    try {
      const devices = await request("/api/devices");
      content.replaceChildren();
      if (!devices.length) {
        const empty = document.createElement("p");
        empty.textContent = "Aucun appareil cryptographique actif n’est associé à ce compte.";
        content.append(empty);
        return;
      }

      devices.forEach(device => {
        const row = document.createElement("section");
        row.className = "setting-row";
        const details = document.createElement("div");
        const title = document.createElement("strong");
        title.textContent = device.label || "Appareil sans nom";
        const metadata = document.createElement("span");
        const created = new Date(device.created_at);
        metadata.textContent = "Ajouté le " + (Number.isNaN(created.getTime()) ? "date inconnue" : created.toLocaleString("fr-FR")) + " · " + device.id.slice(0, 8);
        details.append(title, metadata);

        const revoke = document.createElement("button");
        revoke.type = "button";
        revoke.className = "danger-button";
        revoke.textContent = "Révoquer";
        revoke.addEventListener("click", async () => {
          if (!window.confirm("Révoquer cet appareil ? Ses sessions seront immédiatement invalidées et il ne pourra plus accéder aux conversations.")) return;
          revoke.disabled = true;
          try {
            await request("/api/devices/" + encodeURIComponent(device.id), { method: "DELETE" });
            if (cryptoClient && cryptoClient.deviceId === device.id && currentUser) {
              const { deleteEncryptedSnapshot } = await import("./crypto-storage.js");
              await deleteEncryptedSnapshot(currentUser.id, device.id);
              cryptoClient = null;
            }
            row.remove();
            if (!content.querySelector(".setting-row")) {
              const empty = document.createElement("p");
              empty.textContent = "Aucun appareil cryptographique actif.";
              content.append(empty);
            }
            request("/api/auth/me").catch(() => {
              appView.hidden = true;
              authView.hidden = false;
              currentUser = null;
              setAuthTab("login");
              showAuthStatus("Cet appareil a été révoqué. Reconnectez-vous depuis un appareil autorisé.");
            });
          } catch (error) {
            revoke.disabled = false;
            openSettingsDialog("Révocation impossible", readableError(error));
          }
        });
        row.append(details, revoke);
        content.append(row);
      });
    } catch (error) {
      content.replaceChildren();
      const message = document.createElement("p");
      message.textContent = readableError(error);
      content.append(message);
    }
  }
  async function openBlockedDialog() {
    $("#settings-dialog-title").textContent = "Comptes bloqués";
    const content = $("#settings-dialog-content");
    content.replaceChildren();
    const form = document.createElement("form");
    form.className = "setting-row";
    const field = document.createElement("input");
    field.type = "text";
    field.placeholder = "Pseudonyme à bloquer";
    field.autocomplete = "off";
    field.maxLength = 24;
    field.required = true;
    const add = document.createElement("button");
    add.type = "submit";
    add.textContent = "Bloquer";
    form.append(field, add);
    content.append(form);
    const list = document.createElement("div");
    content.append(list);
    const status = document.createElement("p");
    content.append(status);
    settingsDialog.showModal();

    async function refresh() {
      list.replaceChildren();
      status.textContent = "Chargement…";
      try {
        const blocks = await request("/api/blocks");
        status.textContent = blocks.length ? "" : "Aucun compte bloqué.";
        blocks.forEach(block => {
          const row = document.createElement("section");
          row.className = "setting-row";
          const name = document.createElement("strong");
          name.textContent = block.username;
          const unblock = document.createElement("button");
          unblock.type = "button";
          unblock.className = "danger-button";
          unblock.textContent = "Débloquer";
          unblock.addEventListener("click", async () => {
            unblock.disabled = true;
            try {
              await request("/api/blocks/" + encodeURIComponent(block.username), { method: "DELETE" });
              await refresh();
            } catch (error) {
              unblock.disabled = false;
              status.textContent = readableError(error);
            }
          });
          row.append(name, unblock);
          list.append(row);
        });
      } catch (error) {
        status.textContent = readableError(error);
      }
    }

    form.addEventListener("submit", async event => {
      event.preventDefault();
      add.disabled = true;
      status.textContent = "";
      try {
        await request("/api/blocks", { method: "POST", body: JSON.stringify({ username: field.value }) });
        field.value = "";
        await refresh();
      } catch (error) {
        status.textContent = readableError(error);
      } finally {
        add.disabled = false;
      }
    });
    await refresh();
    field.focus();
  }
  $("#blocked-button").addEventListener("click", openBlockedDialog);
  $("#delete-account-button").addEventListener("click", () => {
    $("#settings-dialog-title").textContent = "Supprimer définitivement le compte";
    const content = $("#settings-dialog-content");
    content.replaceChildren();
    const warning = document.createElement("p");
    warning.textContent = "Cette action est immédiate et irréversible. Votre pseudonyme sera libéré, vos sessions et clés d’appareil seront révoquées, et votre identité sera remplacée par « Utilisateur inconnu » dans les anciennes conversations.";
    const form = document.createElement("form");
    form.className = "setting-form";
    const password = document.createElement("input");
    password.type = "password";
    password.name = "password";
    password.placeholder = "Confirmez avec votre mot de passe";
    password.autocomplete = "current-password";
    password.required = true;
    let otp = null;
    if (currentUser?.two_factor_enabled) {
      otp = document.createElement("input");
      otp.type = "text";
      otp.inputMode = "numeric";
      otp.autocomplete = "one-time-code";
      otp.pattern = "[0-9]{6}";
      otp.maxLength = 6;
      otp.placeholder = "Code OTP à 6 chiffres";
      otp.required = true;
    }
    const submit = document.createElement("button");
    submit.type = "submit";
    submit.className = "danger-button";
    submit.textContent = "Supprimer définitivement";
    const status = document.createElement("p");
    form.append(password);
    if (otp) form.append(otp);
    form.append(submit, status);
    content.append(warning, form);
    settingsDialog.showModal();
    form.addEventListener("submit", async event => {
      event.preventDefault();
      if (!window.confirm("Confirmer la suppression immédiate et définitive de votre compte ?")) return;
      submit.disabled = true;
      status.textContent = "Suppression en cours…";
      try {
        await request("/api/auth/account", {
          method: "DELETE",
          body: JSON.stringify({ password: password.value, ...(otp ? { otp: otp.value.trim() } : {}) }),
        });
        if (currentUser) {
          const { deleteAccountSnapshots } = await import("./crypto-storage.js");
          await deleteAccountSnapshots(currentUser.id);
        }
        currentUser = null;
        cryptoClient = null;
        selectedConversation = null;
        conversations = [];
        if (messagePollTimer) clearInterval(messagePollTimer);
        messagePollTimer = null;
        if (conversationPollTimer) clearInterval(conversationPollTimer);
        conversationPollTimer = null;
        if (incomingCallTimer) clearInterval(incomingCallTimer);
        incomingCallTimer = null;
        await teardownCall(true);
        appView.hidden = true;
        authView.hidden = false;
        settingsDialog.close();
        setAuthTab("register");
        showAuthStatus("Le compte a été supprimé. Votre ancien historique est anonymisé.", true);
      } catch (error) {
        status.textContent = readableError(error);
        submit.disabled = false;
      }
    });
    password.focus();
  });
  $("#logout-button").addEventListener("click", logout);
  $$(".theme-option").forEach(button => button.addEventListener("click", () => applyTheme(button.dataset.theme)));

  try { applyTheme(localStorage.getItem("lauwk-theme") || "dark"); } catch { applyTheme("dark"); }

  request("/api/auth/me").then(result => showAccount(result.user)).catch(() => {
    authView.hidden = false;
    appView.hidden = true;
    setAuthTab("login");
  });
})();