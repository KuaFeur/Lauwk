(() => {
  const $ = (selector, root = document) => root.querySelector(selector);
  const $$ = (selector, root = document) => [...root.querySelectorAll(selector)];
  const authView = $("#auth-view");
  const appView = $("#app-view");
  const loginTab = $("#login-tab");
  const registerTab = $("#register-tab");
  const loginForm = $("#login-panel");
  const registerForm = $("#register-panel");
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
  let activeCall = null;
  let pendingIncomingCall = null;
  let callConnection = null;
  let localCallStream = null;
  let callSignalCursor = 0;
  let pendingIceCandidates = [];
  let callSignalTimer = null;
  let incomingCallTimer = null;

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
  }

  function setBusy(form, busy) {
    const button = $('button[type="submit"]', form);
    button.disabled = busy;
    button.setAttribute("aria-busy", String(busy));
  }

  function initials(username) {
    return (username || "?").trim().slice(0, 1).toUpperCase();
  }

  async function showAccount(user) {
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
    await loadProfile();
    $("#crypto-status").hidden = false;
    $("#crypto-status").textContent = "Déverrouillage du chiffrement de cet appareil…";
    try {
      const { initializeCrypto } = await import("./crypto-client.js");
      cryptoClient = await initializeCrypto(user.id, request);
      if (cryptoClient) {
        $("#crypto-status").hidden = true;
        await loadConversations();
      } else {
        $("#crypto-status").textContent = "Le chiffrement local doit être déverrouillé pour accéder aux discussions.";
        conversations = [];
        renderConversationList();
      }
    } catch (error) {
      cryptoClient = null;
      $("#crypto-status").textContent = "Initialisation cryptographique impossible : " + error.message;
      conversations = [];
      renderConversationList();
    }
    if (incomingCallTimer) clearInterval(incomingCallTimer);
    incomingCallTimer = setInterval(pollIncomingCalls, 2500);
  }

  async function submitAuth(form, path) {
    const payload = Object.fromEntries(new FormData(form).entries());
    setBusy(form, true);
    showAuthStatus("");
    try {
      const result = await request("/api/auth/" + path, {
        method: "POST",
        body: JSON.stringify(payload)
      });
      await showAccount(result.user);
    } catch (error) {
      showAuthStatus(error.message);
    } finally {
      setBusy(form, false);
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
    if (page !== "discussions") $("#page-discussions").classList.remove("chat-open");
    if (page === "calls") loadCallHistory();
  }

  function conversationTitle(conversation) {
    if (conversation.kind === "group") return "Groupe privé";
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
      avatar.textContent = initials(conversationTitle(conversation));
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
          "Initialisez d’abord les clés de cet appareil pour accéder à vos échanges. " + error.message;
      }
    }
  }

  function openConversation(conversation) {
    selectedConversation = conversation;
    $("#chat-title").textContent = conversationTitle(conversation);
    $("#chat-subtitle").textContent = conversation.kind === "group"
      ? (conversation.members?.length || 0) + " membres"
      : "Conversation privée";
    $("#chat-avatar").textContent = initials(conversationTitle(conversation));
    $("#chat-header").hidden = false;
    $("#chat-empty").hidden = true;
    $("#message-area").hidden = false;
    $("#composer").hidden = false;
    $("#page-discussions").classList.add("chat-open");
    $$(".conversation-item").forEach(item => {
      item.classList.toggle("selected", item.dataset.conversationId === conversation.id);
    });
    // The crypto/WASM runtime is not yet connected to this view.
    // No plaintext or placeholder message is ever submitted.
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
    callConnection = new RTCPeerConnection({
      iceServers: [{ urls: "stun:stun.l.google.com:19302" }]
    });
    localCallStream.getTracks().forEach(track => callConnection.addTrack(track, localCallStream));
    callConnection.ontrack = event => {
      $("#remote-audio").srcObject = event.streams[0];
      $("#call-dialog-status").textContent = "Appel connecté.";
    };
    callConnection.onicecandidate = event => {
      if (event.candidate) sendCallSignal("ice", event.candidate.toJSON()).catch(error => {
        $("#call-dialog-status").textContent = error.message;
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
      $("#call-dialog-status").textContent = error.message;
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
      openSettingsDialog("Impossible de lancer l’appel", error.message);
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
      $("#call-dialog-status").textContent = error.message;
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
      message.textContent = error.message;
      container.append(message);
    }
  }

  function openCreateDialog() {
    selectedMembers = [];
    renderSelectedMembers();
    $("#member-input").value = "";
    $("#create-error").textContent = "";
    $("#start-conversation").disabled = true;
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
    // Creation remains locked until the client can establish and persist MLS state.
    $("#start-conversation").disabled = true;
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
      } catch (error) { status.textContent = error.message; }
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
      } catch (error) { status.textContent = error.message; }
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
      method: "POST", body: JSON.stringify({ username })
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
            catch (error) { status.textContent = error.message; remove.disabled = false; }
          });
          row.append(label, date, remove); list.append(row);
        });
      } catch (error) { status.textContent = error.message; }
    }
    add.addEventListener("click", async () => {
      add.disabled = true; status.textContent = "Enregistrement de la clé…";
      try { await createPasskey(); status.textContent = "Clé d’accès ajoutée."; await refresh(); }
      catch (error) { status.textContent = error.message; }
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
      conversations = [];
      if (incomingCallTimer) clearInterval(incomingCallTimer);
      incomingCallTimer = null;
      await teardownCall(true);
      loginForm.reset();
      registerForm.reset();
      setAuthTab("login");
      showAuthStatus("Vous êtes déconnecté.", true);
    } catch (error) {
      openSettingsDialog("Déconnexion impossible", error.message);
    } finally {
      button.disabled = false;
    }
  }

  loginTab.addEventListener("click", () => setAuthTab("login"));
  registerTab.addEventListener("click", () => setAuthTab("register"));
  loginForm.addEventListener("submit", event => { event.preventDefault(); submitAuth(loginForm, "login"); });
  registerForm.addEventListener("submit", event => { event.preventDefault(); submitAuth(registerForm, "register"); });

  $$("[data-page]").forEach(button => button.addEventListener("click", () => showPage(button.dataset.page)));
  $("#create-button").addEventListener("click", openCreateDialog);
  $("#empty-create").addEventListener("click", openCreateDialog);
  $("#empty-create-main").addEventListener("click", openCreateDialog);
  $("#add-member").addEventListener("click", addMember);
  $("#member-input").addEventListener("keydown", event => {
    if (event.key === "Enter") { event.preventDefault(); addMember(); }
  });
  $("#create-form").addEventListener("submit", event => event.preventDefault());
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
  $("#back-to-list").addEventListener("click", () => $("#page-discussions").classList.remove("chat-open"));
  $("#call-button").addEventListener("click", startCall);
  $("#accept-call-button").addEventListener("click", acceptIncomingCall);
  $("#hangup-call-button").addEventListener("click", () => teardownCall(true));
  $("#close-call-dialog").addEventListener("click", () => teardownCall(true));
  $("#attach-button").addEventListener("click", () => openSettingsDialog("Pièces jointes", "L’envoi de fichiers jusqu’à 500 Mo sera activé lorsque le chiffrement des pièces jointes et le transfert seront reliés à cette interface."));
  $("#edit-profile-button").addEventListener("click", openProfileEditor);
  $("#edit-avatar-button").addEventListener("click", openProfileEditor);
  $("#passkey-button").addEventListener("click", openPasskeysDialog);
  $("#passkey-login-button").addEventListener("click", async () => {
    const button = $("#passkey-login-button"); button.disabled = true; showAuthStatus("");
    try { await authenticateWithPasskey(); }
    catch (error) { showAuthStatus(error.message); }
    finally { button.disabled = false; }
  });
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
          } catch (error) { status.textContent = error.message; disable.disabled = false; }
        });
      } else {
        const setup = document.createElement("button");
        setup.type = "button"; setup.className = "primary-button"; setup.textContent = "Générer une clé OTP";
        const secret = document.createElement("input"); secret.readOnly = true; secret.hidden = true;
        const uri = document.createElement("textarea"); uri.readOnly = true; uri.hidden = true;
        const codeLabel = document.createElement("label"); codeLabel.textContent = "Code à six chiffres";
        const code = document.createElement("input"); code.inputMode = "numeric"; code.pattern = "[0-9]{6}"; code.maxLength = 6; code.required = true; code.disabled = true;
        const enable = document.createElement("button"); enable.type = "submit"; enable.className = "primary-button"; enable.textContent = "Activer la double authentification"; enable.disabled = true;
        setup.addEventListener("click", async () => {
          setup.disabled = true;
          try {
            const result = await request("/api/auth/2fa/totp/setup", { method: "POST", body: JSON.stringify({ password: password.value }) });
            secret.hidden = false; secret.value = result.secret;
            uri.hidden = false; uri.value = result.otpauth_uri;
            code.disabled = false; enable.disabled = false;
            status.textContent = "Ajoutez cette clé à votre application d’authentification, puis saisissez le code généré. Conservez la clé en lieu sûr.";
            setup.textContent = "Clé générée";
          } catch (error) { status.textContent = error.message; setup.disabled = false; }
        });
        form.append(setup, secret, uri, codeLabel, code, enable);
        form.addEventListener("submit", async event => {
          event.preventDefault(); enable.disabled = true;
          try {
            await request("/api/auth/2fa/totp/enable", { method: "POST", body: JSON.stringify({ password: password.value, code: code.value }) });
            $("#twofa-button span").textContent = "Activée — gérer";
            status.textContent = "Double authentification activée. Le code OTP sera demandé à chaque connexion.";
            form.remove();
          } catch (error) { status.textContent = error.message; enable.disabled = false; }
        });
      }
      content.append(form, status);
      password.focus();
    } catch (error) { content.replaceChildren(); status.textContent = error.message; content.append(status); }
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
            openSettingsDialog("Révocation impossible", error.message);
          }
        });
        row.append(details, revoke);
        content.append(row);
      });
    } catch (error) {
      content.replaceChildren();
      const message = document.createElement("p");
      message.textContent = error.message;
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
              status.textContent = error.message;
            }
          });
          row.append(name, unblock);
          list.append(row);
        });
      } catch (error) {
        status.textContent = error.message;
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
        status.textContent = error.message;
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
    const submit = document.createElement("button");
    submit.type = "submit";
    submit.className = "danger-button";
    submit.textContent = "Supprimer définitivement";
    const status = document.createElement("p");
    form.append(password, submit, status);
    content.append(warning, form);
    settingsDialog.showModal();
    form.addEventListener("submit", async event => {
      event.preventDefault();
      if (!window.confirm("Confirmer la suppression immédiate et définitive de votre compte ?")) return;
      submit.disabled = true;
      status.textContent = "Suppression en cours…";
      try {
        await request("/api/auth/account", { method: "DELETE", body: JSON.stringify({ password: password.value }) });
        currentUser = null;
        conversations = [];
        appView.hidden = true;
        authView.hidden = false;
        settingsDialog.close();
        setAuthTab("register");
        showAuthStatus("Le compte a été supprimé. Votre ancien historique est anonymisé.", true);
      } catch (error) {
        status.textContent = error.message;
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