(() => {
  const loginTab = document.querySelector("#login-tab");
  const registerTab = document.querySelector("#register-tab");
  const loginForm = document.querySelector("#login-panel");
  const registerForm = document.querySelector("#register-panel");
  const accountPanel = document.querySelector("#account-panel");
  const statusBox = document.querySelector("#status");
  const logoutButton = document.querySelector("#logout-button");

  function showStatus(message, success = false) {
    statusBox.textContent = message;
    statusBox.classList.toggle("success", success);
    statusBox.hidden = !message;
  }

  function showTab(tab) {
    const registering = tab === "register";
    loginTab.classList.toggle("is-active", !registering);
    registerTab.classList.toggle("is-active", registering);
    loginTab.setAttribute("aria-selected", String(!registering));
    registerTab.setAttribute("aria-selected", String(registering));
    loginForm.hidden = registering;
    registerForm.hidden = !registering;
    accountPanel.hidden = true;
    showStatus("");
  }

  async function request(path, payload) {
    const response = await fetch("/api/auth/" + path, {
      method: payload ? "POST" : "GET",
      credentials: "same-origin",
      headers: payload ? { "Content-Type": "application/json" } : {},
      body: payload ? JSON.stringify(payload) : undefined
    });
    if (response.status === 204) return { ok: response.ok };
    const data = await response.json().catch(() => ({}));
    if (!response.ok) throw new Error(data.error || "Une erreur est survenue. Réessaie.");
    return data;
  }

  function setBusy(form, busy) {
    const button = form.querySelector('button[type="submit"]');
    button.disabled = busy;
    button.setAttribute("aria-busy", String(busy));
  }

  function showAccount(user) {
    loginForm.hidden = true;
    registerForm.hidden = true;
    loginTab.hidden = true;
    registerTab.hidden = true;
    accountPanel.hidden = false;
    document.querySelector("#account-name").textContent = user.display_name;
    document.querySelector("#account-email").textContent = user.email;
    showStatus("Connexion établie.", true);
  }

  async function submitForm(form, path) {
    const data = Object.fromEntries(new FormData(form).entries());
    setBusy(form, true);
    showStatus("");
    try {
      const result = await request(path, data);
      showAccount(result.user);
    } catch (error) {
      showStatus(error.message);
    } finally {
      setBusy(form, false);
    }
  }

  loginTab.addEventListener("click", () => showTab("login"));
  registerTab.addEventListener("click", () => showTab("register"));
  loginForm.addEventListener("submit", event => {
    event.preventDefault();
    submitForm(loginForm, "login");
  });
  registerForm.addEventListener("submit", event => {
    event.preventDefault();
    submitForm(registerForm, "register");
  });
  logoutButton.addEventListener("click", async () => {
    logoutButton.disabled = true;
    try {
      await request("logout", {});
      loginTab.hidden = false;
      registerTab.hidden = false;
      loginForm.reset();
      registerForm.reset();
      showTab("login");
      showStatus("Vous êtes déconnecté.", true);
    } catch (error) {
      showStatus(error.message);
    } finally {
      logoutButton.disabled = false;
    }
  });

  request("me").then(result => showAccount(result.user)).catch(() => {
    showTab("login");
  });
})();
