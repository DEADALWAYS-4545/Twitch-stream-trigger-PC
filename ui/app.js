(() => {
  const { invoke } = window.__TAURI__.core;
  const { listen } = window.__TAURI__.event;

  let activeTab = "home";
  let sidebarCollapsed = false;
  let historyFilter = "all";
  let eventFilter = "all";
  let snap = null;
  let prevLoginOpen = false;
  let prevViewerOpen = false;
  let lastStatusMsg = "";
  let channelInputDraft = "";
  let vodCountDraft = 1;
  let clientIdDraft = "";
  let redirectUriDraft = "http://localhost:17563/callback";
  let githubRepoDraft = "DEADALWAYS-4545/Twitch-stream-trigger-PC";
  let githubTokenDraft = "";

  // Button loading/delay state
  let checkingLive = false;
  let importingFollows = false;
  let checkingUpdates = false;
  let applyingUpdate = false;

  // Notification center state (right corner)
  let notifications = []; // { id, msg, time }
  let activeToasts = [];  // { id, msg }
  let notifOpen = false;
  let unreadNotifs = 0;
  let notifSeq = 1;

  function esc(v) {
    return String(v ?? "")
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;")
      .replace(/'/g, "&#39;");
  }

  function fmtSec(sec) {
    const s = Math.max(0, Math.floor(sec || 0));
    const m = Math.floor(s / 60);
    const r = s % 60;
    return `${String(m).padStart(2, "0")}:${String(r).padStart(2, "0")}`;
  }

  function fmtTime(epochMs) {
    try {
      return new Date(epochMs).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", second: "2-digit" });
    } catch {
      return "";
    }
  }

  function fmtDateTime(epochMs) {
    try {
      return new Date(epochMs).toLocaleString([], {
        month: "short",
        day: "numeric",
        hour: "2-digit",
        minute: "2-digit",
      });
    } catch {
      return "";
    }
  }

  function fmtRelative(epochMs) {
    const diffSec = Math.max(0, Math.floor((Date.now() - epochMs) / 1000));
    if (diffSec < 60) return "just now";
    const m = Math.floor(diffSec / 60);
    if (m < 60) return `${m}m ago`;
    const h = Math.floor(m / 60);
    return `${h}h ago`;
  }

  function classifyHistory(reason) {
    const r = String(reason || "").toUpperCase();
    if (r.includes("COMPLETED")) return { key: "completed", label: "Completed", badge: "green" };
    if (r.includes("SKIP")) return { key: "skipped", label: "Skipped", badge: "warn" };
    if (r.includes("STOP")) return { key: "stopped", label: "Stopped", badge: "live" };
    if (r.includes("ENDED")) return { key: "ended", label: "Stream Ended", badge: "info" };
    return { key: "other", label: reason || "Other", badge: "" };
  }

  function pushNotification(msg) {
    const clean = String(msg || "").trim();
    if (!clean) return;
    const id = notifSeq++;
    notifications.unshift({ id, msg: clean, time: Date.now() });
    if (notifications.length > 30) notifications.length = 30;
    if (!notifOpen) unreadNotifs += 1;

    activeToasts.push({ id, msg: clean });
    if (activeToasts.length > 3) activeToasts.shift();
    setTimeout(() => {
      activeToasts = activeToasts.filter((t) => t.id !== id);
      renderToastsOnly();
    }, 4000);
    renderToastsOnly();
    if (notifOpen) renderNotifCenterOnly();
  }

  function safeInvoke(cmd, args) {
    return invoke(cmd, args).catch((e) => console.error(cmd, e));
  }

  function saveSettingsPatch(patch) {
    if (!snap) return;
    safeInvoke("update_settings", { settings: { ...snap.settings, ...patch } });
  }

  function syncEmbeddedWebviews() {
    if (!snap) return;
    const slot = document.getElementById("webview-slot");
    const rect = slot ? slot.getBoundingClientRect() : null;
    const hasSlot = !!rect && rect.width >= 10 && rect.height >= 10;

    const showLogin = snap.loginOpen && activeTab === "login" && hasSlot;
    const showViewer = snap.viewerOpen && activeTab === "player" && hasSlot;
    // Child WebView2 is a native HWND above HTML z-index, so shrink its right edge
    // when the Notification Center is open on the Player tab so notifications stay visible.
    const notifGutter = notifOpen && activeTab === "player" ? 336 : 0;

    safeInvoke("set_webview_bounds", {
      label: "twitch-login",
      x: showLogin ? rect.left : 0,
      y: showLogin ? rect.top : 0,
      width: showLogin ? Math.max(100, rect.width - notifGutter) : 0,
      height: showLogin ? rect.height : 0,
      visible: showLogin,
    });
    safeInvoke("set_webview_bounds", {
      label: "twitch-viewer",
      x: showViewer ? rect.left : 0,
      y: showViewer ? rect.top : 0,
      width: showViewer ? Math.max(100, rect.width - notifGutter) : 0,
      height: showViewer ? rect.height : 0,
      visible: showViewer,
    });
  }

  window.addEventListener("resize", () => syncEmbeddedWebviews());

  function renderNotifCenterOnly() {
    const layer = document.getElementById("notif-center-layer");
    if (!layer) return;
    if (!notifOpen) {
      layer.innerHTML = "";
      return;
    }
    layer.innerHTML = `
      <div class="notif-center ${activeTab === "player" ? "on-player" : ""}" id="notif-center">
        <div class="notif-header">
          <span>Notifications (${notifications.length})</span>
          <div class="row nowrap" style="gap:4px;">
            ${notifications.length > 0 ? `<button class="btn ghost sm" data-action="clear-notifs">Clear</button>` : ""}
            <button class="btn ghost sm" data-action="toggle-notifs">✕</button>
          </div>
        </div>
        <div class="notif-list">
          ${notifications.length === 0
            ? `<div class="empty">No notifications yet.</div>`
            : notifications.map((n) => `
                <div class="notif-item">
                  <div>${esc(n.msg)}</div>
                  <div class="notif-time">${fmtTime(n.time)}</div>
                </div>
              `).join("")}
        </div>
      </div>
    `;
  }

  function renderToastsOnly() {
    const layer = document.getElementById("toast-layer");
    if (!layer) return;
    if (activeToasts.length === 0 || activeTab === "player") {
      layer.innerHTML = "";
      return;
    }
    layer.innerHTML = `
      <div class="toast-stack" id="toast-stack">
        ${activeToasts.map((t) => `
          <div class="toast-pop" data-dismiss-toast="${t.id}">${esc(t.msg)}</div>
        `).join("")}
      </div>
    `;
  }

  function preserveAndRender() {
    const prevContent = document.getElementById("main-scroll");
    const savedScrollTop = prevContent ? prevContent.scrollTop : 0;

    const activeEl = document.activeElement;
    const focusId = activeEl && activeEl.id ? activeEl.id : null;
    const selStart = activeEl && typeof activeEl.selectionStart === "number" ? activeEl.selectionStart : null;
    const selEnd = activeEl && typeof activeEl.selectionEnd === "number" ? activeEl.selectionEnd : null;

    const openDetails = new Set(
      Array.from(document.querySelectorAll("details[id][open]")).map((d) => d.id)
    );

    render();

    openDetails.forEach((id) => {
      const el = document.getElementById(id);
      if (el) el.open = true;
    });

    const nextContent = document.getElementById("main-scroll");
    if (nextContent) nextContent.scrollTop = savedScrollTop;

    if (focusId) {
      const nextEl = document.getElementById(focusId);
      if (nextEl) {
        nextEl.focus();
        if (selStart !== null && selEnd !== null && typeof nextEl.setSelectionRange === "function") {
          try { nextEl.setSelectionRange(selStart, selEnd); } catch {}
        }
      }
    }
  }

  function renderUpdateCard(u) {
    if (!u) return "";
    const channelLabel = u.prerelease ? "Beta" : "Stable";
    const channelBadge = u.prerelease ? "warn" : "green";
    const notes = (u.releaseNotes || "").trim() || "Bug fixes and improvements.";
    return `
      <div class="card col" style="border-color: rgba(145, 70, 255, 0.55);">
        <div class="row between">
          <div class="row">
            <strong>Update available — v${esc(u.version)}</strong>
            <span class="badge ${channelBadge}">${channelLabel}</span>
            ${u.expectedSha256 ? `<span class="badge info">SHA-256 verified</span>` : ""}
          </div>
          <div class="row nowrap">
            ${applyingUpdate
              ? `<button class="btn sm loading" disabled><span class="spinner"></span> Installing…</button>`
              : `<button class="btn sm" data-action="apply-update">Update & Restart</button>`}
            <button class="btn secondary sm" data-action="open-url" data-url="${esc(u.downloadUrl)}">Download</button>
          </div>
        </div>
        <div class="muted" style="white-space: pre-wrap; background: var(--bg); border: 1px solid var(--border); border-radius: 8px; padding: 10px 12px; max-height: 150px; overflow-y: auto;">${esc(notes)}</div>
      </div>
    `;
  }

  function renderHome(s) {
    const updateBanner = renderUpdateCard(s.updateInfo);
    if (!s.account) {
      if (s.deviceCode) {
        return `
          <div class="card hero col">
            <h2>Finish signing in</h2>
            <p class="sub">Enter this code in your browser to connect Twitch:</p>
            <div class="row mt8">
              <span class="badge warn" style="font-size:16px;padding:6px 14px;">${esc(s.deviceCode.userCode)}</span>
              <button class="btn" data-action="open-url" data-url="${esc(s.deviceCode.verificationUri)}">Open Twitch</button>
              <button class="btn secondary" data-action="cancel-login">Cancel</button>
            </div>
          </div>
        `;
      }
      return `
        ${updateBanner}
        <div class="card hero col">
          <h2>Sign in to Twitch</h2>
          <p class="sub">Opens in your normal browser (already signed in to Twitch).</p>
          <div class="row mt8">
            <input id="dash-client-id" class="grow" type="text" placeholder="Enter your Twitch Client ID" value="${esc(clientIdDraft)}" />
            <button class="btn" data-action="start-login">Stay Signed In (Recommended)</button>
            <button class="btn secondary" data-action="start-redirect-login">Browser Redirect (~4h)</button>
          </div>
          <span class="muted">Why? Twitch's browser redirect token lasts ~4 hours (no refresh token). Device code auto-renews in the background so you stay signed in.</span>
          <details id="setup-help" class="inline mt8">
            <summary>First time? Setup help</summary>
            <div class="col mt8">
              <span class="muted">If using Browser Redirect, add this Redirect URL in your Twitch Developer Console:</span>
              <div class="row">
                <code>${esc(s.settings.redirectUri)}</code>
                <button class="btn secondary sm" data-action="copy-redirect">Copy</button>
              </div>
            </div>
          </details>
        </div>
      `;
    }

    const totalQueued = s.liveQueue.length + s.vodQueue.length;
    const targetSec = (s.active ? s.active.durationMinutes : s.settings.defaultDurationMinutes) * 60;
    const pct = s.active ? Math.min(100, (s.elapsedSec / targetSec) * 100) : 0;

    const nowPlaying = s.active
      ? `
        <div class="card hero col">
          <div class="row between">
            <div class="row">
              <span class="badge live">${esc(s.active.kind)}</span>
              <h2 style="margin:0;">${esc(s.active.broadcasterName)}</h2>
            </div>
            <span class="muted">${fmtSec(s.elapsedSec)} / ${fmtSec(targetSec)}</span>
          </div>
          <p class="sub">${esc(s.active.title)}</p>
          <div class="progress"><div style="width:${pct}%"></div></div>
          <div class="row mt8">
            <button class="btn" data-tab="player">Open Player</button>
            <button class="btn secondary" data-action="toggle-timer">${s.timerRunning ? "Pause" : "Resume"}</button>
            <button class="btn secondary" data-action="skip-session">Next</button>
            <button class="btn secondary" data-action="save-active">Save</button>
            <button class="btn danger sm" data-action="stop-session">Stop</button>
          </div>
        </div>
      `
      : `
        <div class="card hero">
          <div class="row between">
            <div class="col gap2">
              <h2>${totalQueued > 0 ? "Ready to watch" : "Nothing playing"}</h2>
              <p class="sub">
                ${totalQueued > 0
                  ? `${totalQueued} stream${totalQueued === 1 ? "" : "s"} waiting in your queue.`
                  : s.monitoring
                  ? "Watching for live channels. Player stays closed to save RAM."
                  : "Turn on auto-watch or add channels to start."}
              </p>
            </div>
            <div class="row">
              ${totalQueued > 0 ? `<button class="btn" data-action="start-queue">Start Watching</button>` : ""}
              ${s.channels.length === 0 ? `<button class="btn secondary" data-tab="channels">Add Channels</button>` : ""}
            </div>
          </div>
          <div class="row between mt16" style="padding-top:14px;border-top:1px solid var(--border);">
            <label class="check">
              <input type="checkbox" id="toggle-monitoring" ${s.monitoring ? "checked" : ""} />
              Auto-watch live channels
            </label>
            <span class="badge ${s.viewerOpen ? "green" : ""}">
              ${s.viewerOpen ? "Player open" : "Player off (0 MB RAM)"}
            </span>
          </div>
        </div>
      `;

    const checkBtnHtml = checkingLive
      ? `<button class="btn secondary sm loading" disabled><span class="spinner"></span> Checking…</button>`
      : `<button class="btn secondary sm" data-action="refresh-status">Check Live Now</button>`;

    const upNext = `
      <div class="card">
        <div class="row between">
          <h3>Up Next Live (${s.liveQueue.length})</h3>
          ${s.channels.length > 0 ? checkBtnHtml : ""}
        </div>
        ${s.liveQueue.length === 0
          ? `<div class="empty">No live streams queued right now.</div>`
          : `<div class="list mt8">
              ${s.liveQueue.map((item) => `
                <div class="list-item">
                  <div class="col gap2">
                    <div class="row">
                      <span class="list-title">${esc(item.broadcasterName)}</span>
                      <span class="badge live">Live</span>
                    </div>
                    <span class="muted ellipsis">${esc(item.title)}</span>
                  </div>
                  <div class="row nowrap">
                    <button class="btn sm" data-action="launch-item" data-source="live" data-id="${esc(item.id)}">Watch</button>
                    <button class="btn ghost sm" data-action="remove-item" data-source="live" data-id="${esc(item.id)}">Remove</button>
                  </div>
                </div>
              `).join("")}
            </div>`}
      </div>
    `;

    const dismissedSet = new Set(s.dismissedSourceIds || []);
    const vodWatchList = `
      <div class="card">
        <div class="section-head">
          <h3>VOD Watch List (${s.vodQueue.length})</h3>
          <div class="row nowrap">
            <label class="check muted" title="Automatically play queued VODs when no channels are live">
              <input type="checkbox" id="toggle-auto-vod" ${s.settings.autoPlayCatchUpVods ? "checked" : ""} />
              Auto-watch
            </label>
            <button class="btn ghost xs" data-tab="channels">Find VODs</button>
          </div>
        </div>
        ${s.vodQueue.length === 0
          ? `<div class="empty">No VODs in your watch list. Open Channels → VODs to add some.</div>`
          : `<div class="list mt8">
              ${s.vodQueue.map((item) => `
                <div class="list-item">
                  <div class="col gap2">
                    <div class="row">
                      <span class="list-title">${esc(item.broadcasterName)}</span>
                      <span class="badge">VOD</span>
                      ${dismissedSet.has(item.sourceId) ? `<span class="badge warn">Skipped</span>` : ""}
                    </div>
                    <span class="muted ellipsis">${esc(item.title)}</span>
                  </div>
                  <div class="row nowrap">
                    <button class="btn sm" data-action="launch-item" data-source="vod" data-id="${esc(item.id)}">Watch</button>
                    <button class="btn secondary sm" data-action="skip-vod" data-id="${esc(item.id)}">Skip</button>
                    <button class="btn ghost sm" data-action="remove-vod" data-id="${esc(item.id)}">Remove</button>
                  </div>
                </div>
              `).join("")}
            </div>`}
      </div>
    `;

    return `${updateBanner}${nowPlaying}<div class="home-grid">${upNext}${vodWatchList}</div>`;
  }

  function renderVods(s) {
    const dismissedSet = new Set(s.dismissedSourceIds || []);
    return `
      <div class="card">
        <div class="section-head">
          <h3>Latest VODs (${s.vods.length})</h3>
          <button class="btn secondary sm" data-tab="channels">Find VODs in Channels</button>
        </div>
        ${s.vods.length === 0
          ? `<div class="empty">No VODs fetched yet. Click "VODs" on any channel in the Channels tab.</div>`
          : `<div class="grid-2">
              ${s.vods.map((v) => `
                <div class="ch-card">
                  <div class="ch-info">
                    <div class="ch-name">
                      <span class="ellipsis" title="${esc(v.title)}">${esc(v.title)}</span>
                      ${dismissedSet.has(v.id) ? `<span class="badge warn">Skipped</span>` : ""}
                    </div>
                    <div class="ch-sub">${esc(v.broadcasterName)} · ${esc(v.duration)}</div>
                  </div>
                  <div class="ch-actions">
                    <button class="btn xs" data-action="watch-vod" data-id="${esc(v.id)}">Watch</button>
                    <button class="btn secondary xs" data-action="queue-vod" data-id="${esc(v.id)}">+ List</button>
                    <button class="btn ghost xs" data-action="remove-fetched-vod" data-id="${esc(v.id)}" title="Remove">✕</button>
                  </div>
                </div>
              `).join("")}
            </div>`}
      </div>
    `;
  }

  function renderLive(s) {
    const liveChannels = s.channels.filter((c) => c.liveStatus === "Live");
    const refreshBtn = checkingLive
      ? `<button class="btn secondary sm loading" disabled><span class="spinner"></span> Checking…</button>`
      : `<button class="btn secondary sm" data-action="refresh-status">Refresh</button>`;

    const body = liveChannels.length === 0
      ? `<div class="empty">Nobody is live right now. Turn on Auto-watch or click Refresh.</div>`
      : `<div class="grid-2">
          ${liveChannels.map((ch) => `
            <div class="ch-card is-live">
              <div class="ch-info">
                <div class="ch-name"><span class="live-dot"></span><span class="ellipsis">${esc(ch.displayName)}</span></div>
                <div class="ch-sub" title="${esc(ch.streamTitle || "")}">${esc(ch.streamTitle || "Live Stream")}</div>
              </div>
              <div class="ch-actions">
                <button class="btn xs" data-action="watch-channel" data-id="${esc(ch.id)}">Watch</button>
                <button class="btn secondary xs" data-action="queue-channel" data-id="${esc(ch.id)}">+ Queue</button>
              </div>
            </div>
          `).join("")}
        </div>`;

    return `
      <div class="card">
        <div class="section-head">
          <div class="row">
            <span class="live-dot"></span>
            <h3>Currently Live (${liveChannels.length})</h3>
          </div>
          ${refreshBtn}
        </div>
        ${body}
      </div>
    `;
  }

  function renderChannelCard(ch, isDisabled) {
    const isLive = ch.liveStatus === "Live";
    return `
      <div class="ch-card ${isLive ? "is-live" : ""} ${isDisabled ? "is-disabled" : ""}">
        <div class="ch-info">
          <div class="ch-name">
            <span class="${isLive ? "live-dot" : "off-dot"}"></span>
            <span class="ellipsis">${esc(ch.displayName)}</span>
          </div>
          <div class="ch-sub" title="${esc(ch.streamTitle || `@${ch.loginName}`)}">${esc(ch.streamTitle || `@${ch.loginName}`)}</div>
        </div>
        <div class="ch-actions">
          ${isLive ? `<button class="btn xs" data-action="watch-channel" data-id="${esc(ch.id)}">Watch</button>` : ""}
          <button class="btn secondary xs" data-action="load-vods" data-id="${esc(ch.id)}" title="Fetch latest ${vodCountDraft} VOD(s) to Home">VODs</button>
          <button class="btn secondary xs" data-action="toggle-channel" data-id="${esc(ch.id)}">${isDisabled ? "Enable" : "Disable"}</button>
          <button class="btn ghost xs" data-action="remove-channel" data-id="${esc(ch.id)}" title="Remove">✕</button>
        </div>
      </div>
    `;
  }

  function renderChannels(s) {
    const activeChannels = s.channels.filter((c) => c.enabled);
    const disabledChannels = s.channels.filter((c) => !c.enabled);

    const refreshBtn = checkingLive
      ? `<button class="btn secondary sm loading" disabled><span class="spinner"></span> Checking…</button>`
      : `<button class="btn secondary sm" data-action="refresh-status">Refresh</button>`;

    const importBtn = importingFollows
      ? `<button class="btn secondary sm loading" disabled><span class="spinner"></span> Importing…</button>`
      : `<button class="btn secondary sm" data-action="import-followed">Import Follows</button>`;

    const activeSection = `
      <div class="card">
        <div class="section-head">
          <h3>Active Channels (${activeChannels.length})</h3>
          <div class="row nowrap">
            <span class="muted">VOD count:</span>
            <input id="vod-count-input" type="number" min="1" max="100" value="${esc(vodCountDraft)}" title="Number of VODs to fetch (1-100)" />
            ${refreshBtn}
          </div>
        </div>
        ${activeChannels.length === 0
          ? `<div class="empty">No active channels yet. Add one above or enable an imported channel below.</div>`
          : `<div class="grid-2">${activeChannels.map((c) => renderChannelCard(c, false)).join("")}</div>`}
      </div>
    `;

    const disabledSection = disabledChannels.length === 0 ? "" : `
      <details id="disabled-channels" open>
        <summary>Imported / Disabled (${disabledChannels.length})</summary>
        <div class="grid-2 mt12">
          ${disabledChannels.map((c) => renderChannelCard(c, true)).join("")}
        </div>
      </details>
    `;

    const savedSection = s.savedStreams.length === 0 ? "" : `
      <details id="saved-streams">
        <summary>Saved (${s.savedStreams.length})</summary>
        <div class="grid-2 mt12">
          ${s.savedStreams.map((b) => `
            <div class="ch-card">
              <div class="ch-info">
                <div class="ch-name"><span class="ellipsis">${esc(b.broadcasterName)}</span> <span class="badge">${esc(b.kind)}</span></div>
                <div class="ch-sub">${esc(b.title)}</div>
              </div>
              <div class="ch-actions">
                <button class="btn xs" data-action="open-saved" data-id="${esc(b.id)}">Watch</button>
                <button class="btn ghost xs" data-action="remove-saved" data-id="${esc(b.id)}">✕</button>
              </div>
            </div>
          `).join("")}
        </div>
      </details>
    `;

    return `
      <div class="card">
        <div class="row">
          <input id="channel-input" class="grow" type="text" placeholder="Add channel name or twitch.tv/..." value="${esc(channelInputDraft)}" />
          <button class="btn sm" data-action="add-channel">Add</button>
          ${importBtn}
        </div>
      </div>
      ${activeSection}
      ${disabledSection}
      ${savedSection}
    `;
  }

  function renderLast24h(s) {
    const events = s.streamEvents || [];
    const evCounts = {
      all: events.length,
      started: events.filter((e) => e.eventType === "Started").length,
      ended: events.filter((e) => e.eventType === "Ended").length,
    };
    const filteredEvents = eventFilter === "all"
      ? events
      : events.filter((e) => e.eventType.toLowerCase() === eventFilter);
    const evChips = [
      { key: "all", label: `All (${evCounts.all})` },
      { key: "started", label: `Started (${evCounts.started})` },
      { key: "ended", label: `Ended (${evCounts.ended})` },
    ].map((c) => `
      <button class="chip ${eventFilter === c.key ? "active" : ""}" data-event-filter="${c.key}">${c.label}</button>
    `).join("");

    return `
      <div class="card">
        <div class="row between">
          <h3>Last 24 Hours — Streams</h3>
          <div class="row nowrap">
            <button class="btn secondary sm" data-action="catch-up-24h">Collect Missed VODs</button>
            ${events.length > 0 ? `<button class="btn sm" data-action="queue-all-24h">Add All to Queue</button>` : ""}
          </div>
        </div>
        <div class="row between mt8">
          <div class="chips">${evChips}</div>
          <label class="check muted">
            <input type="checkbox" id="opt-auto-collect-vods" ${s.settings.autoCollectMissedVods !== false ? "checked" : ""} />
            Auto-collect on open
          </label>
        </div>
        ${filteredEvents.length === 0
          ? `<div class="empty mt12">No streams started or ended in the last 24 hours. Click "Collect Missed VODs" to scan channels while the app was off.</div>`
          : `<div class="grid-2 mt12">
              ${filteredEvents.map((e) => `
                <div class="ch-card ${e.eventType === "Started" ? "is-live" : ""}">
                  <div class="ch-info">
                    <div class="ch-name">
                      <span class="${e.eventType === "Started" ? "live-dot" : "off-dot"}"></span>
                      <span class="ellipsis">${esc(e.broadcasterName)}</span>
                      <span class="badge ${e.eventType === "Started" ? "live" : "info"}">${esc(e.eventType)}</span>
                      <span class="muted" title="${esc(fmtDateTime(e.at))}">${fmtRelative(e.at)}</span>
                    </div>
                    <div class="ch-sub" title="${esc(e.title)}">${esc(e.title)}</div>
                  </div>
                  <div class="ch-actions">
                    <button class="btn xs" data-action="queue-event" data-id="${esc(e.id)}">+ Queue</button>
                  </div>
                </div>
              `).join("")}
            </div>`}
      </div>
    `;
  }

  function renderHistory(s) {
    const items = s.history.map((h) => ({ ...h, meta: classifyHistory(h.reason) }));
    const counts = {
      all: items.length,
      completed: items.filter((x) => x.meta.key === "completed").length,
      skipped: items.filter((x) => x.meta.key === "skipped").length,
      stopped: items.filter((x) => x.meta.key === "stopped").length,
      ended: items.filter((x) => x.meta.key === "ended").length,
      other: items.filter((x) => x.meta.key === "other").length,
    };
    const filtered = historyFilter === "all"
      ? items
      : items.filter((x) => x.meta.key === historyFilter);

    const chips = [
      { key: "all", label: `All (${counts.all})` },
      { key: "completed", label: `Completed (${counts.completed})` },
      { key: "skipped", label: `Skipped (${counts.skipped})` },
      { key: "stopped", label: `Stopped (${counts.stopped})` },
      { key: "ended", label: `Stream Ended (${counts.ended})` },
      { key: "other", label: `Other (${counts.other})` },
    ].map((c) => `
      <button class="chip ${historyFilter === c.key ? "active" : ""}" data-history-filter="${c.key}">${c.label}</button>
    `).join("");

    return `
      <div class="card">
        <div class="row between">
          <h3>Playback History</h3>
          <span class="muted">${filtered.length} shown</span>
        </div>
        <div class="chips mt8">${chips}</div>
        ${filtered.length === 0
          ? `<div class="empty mt12">No history entries match this filter yet.</div>`
          : `<div class="list mt12">
              ${filtered.map((h) => `
                <div class="list-item">
                  <div class="col gap2">
                    <div class="row">
                      <span class="list-title">${esc(h.broadcasterName)}</span>
                      <span class="badge">${esc(h.kind)}</span>
                    </div>
                    <span class="muted ellipsis">${esc(h.title)}</span>
                  </div>
                  <div class="row nowrap">
                    <span class="badge ${h.meta.badge}">${esc(h.meta.label)}</span>
                    <span class="muted">${fmtDateTime(h.at)}</span>
                  </div>
                </div>
              `).join("")}
            </div>`}
      </div>
    `;
  }

  function renderSettings(s) {
    return `
      <div class="card col">
        <h3>Playback</h3>
        <label class="check">
          <input type="checkbox" id="opt-auto-start" ${s.settings.autoStartQueue ? "checked" : ""} />
          Auto-play live streams when they come online
        </label>
        <label class="check">
          <input type="checkbox" id="opt-auto-vod" ${s.settings.autoPlayCatchUpVods ? "checked" : ""} />
          Play queued VODs when no channels are live
        </label>
        <label class="check">
          <input type="checkbox" id="opt-destroy-idle" ${s.settings.destroyViewerWhenIdle ? "checked" : ""} />
          Close player automatically when idle (saves RAM)
        </label>
        <label class="check">
          <input type="checkbox" id="opt-close-to-tray" ${s.settings.closeToTray !== false ? "checked" : ""} />
          Close to system tray instead of quitting
        </label>
        <div class="row mt8">
          <span class="muted">Minutes per stream</span>
          <input id="opt-duration" type="number" min="1" max="240" value="${esc(s.settings.defaultDurationMinutes)}" />
          <span class="muted" style="margin-left:12px;">Check interval (sec)</span>
          <input id="opt-poll" type="number" min="30" max="300" value="${esc(s.settings.pollingIntervalSeconds)}" />
        </div>
      </div>

      <details id="adv-twitch">
        <summary>Twitch Setup (Client ID & Redirect URL)</summary>
        <div class="col mt12">
          <input id="settings-client-id" type="text" placeholder="Twitch Public Client ID" value="${esc(clientIdDraft)}" />
          <div class="row">
            <input id="settings-redirect-uri" class="grow" type="text" placeholder="http://localhost:17563/callback" value="${esc(redirectUriDraft)}" />
            <button class="btn secondary sm" data-action="copy-redirect">Copy</button>
          </div>
          <span class="muted">Add this exact Redirect URL in your Twitch Developer Console. Never enter a Client Secret.</span>
        </div>
      </details>

      <div class="card col">
        <div class="row between">
          <h3>Updates</h3>
          <span class="badge">v${esc(s.appVersion)} · ${s.settings.betaChannel ? "Beta" : "Stable"}</span>
        </div>
        <div class="row">
          <input id="settings-repo" class="grow" type="text" placeholder="owner/repo" value="${esc(githubRepoDraft)}" />
          <label class="check muted">
            <input type="checkbox" id="opt-beta" ${s.settings.betaChannel ? "checked" : ""} />
            Beta channel
          </label>
          ${checkingUpdates
            ? `<button class="btn secondary sm loading" disabled><span class="spinner"></span> Checking…</button>`
            : `<button class="btn sm" data-action="check-updates">Check Updates</button>`}
        </div>
        <details id="adv-private-repo" class="inline">
          <summary>Private repo? Optional GitHub Token</summary>
          <div class="col mt8">
            <input id="settings-token" type="text" placeholder="Read-only GitHub token (only needed if repo is Private)" value="${esc(githubTokenDraft)}" />
            <span class="muted">Works without a token when the repo is Public. Add a read-only token (Contents: Read) to keep it Private.</span>
          </div>
        </details>
        <div class="row">
          <span class="muted">Direct installer:</span>
          <button class="btn ghost sm" data-action="open-url" data-url="https://github.com/DEADALWAYS-4545/Twitch-stream-trigger-PC/releases/latest/download/TwitchStreamQueuePC-Setup.exe">
            Download Setup from GitHub
          </button>
          <button class="btn ghost sm" data-action="open-url" data-url="https://github.com/DEADALWAYS-4545/Twitch-stream-trigger-PC">
            View Repo
          </button>
        </div>
        ${renderUpdateCard(s.updateInfo)}
      </div>

      <details id="adv-updates">
        <summary>Account & Local Data</summary>
        <div class="row mt12">
          <button class="btn secondary sm" data-action="clear-dismissed">Clear Skipped (${(s.dismissedSourceIds || []).length})</button>
          <button class="btn secondary sm" data-action="disconnect">Sign out</button>
          <button class="btn danger sm" data-action="clear-all">Reset All Data</button>
        </div>
      </details>
    `;
  }

  function renderLoginView() {
    return `
      <div class="webview-panel">
        <div class="webview-bar">
          <strong>Sign in with Twitch</strong>
          <button class="btn secondary sm" data-action="cancel-login">Cancel</button>
        </div>
        <div id="webview-slot" class="webview-slot"></div>
      </div>
    `;
  }

  function renderPlayerView(s) {
    const targetSec = (s.active ? s.active.durationMinutes : s.settings.defaultDurationMinutes) * 60;
    return `
      <div class="webview-panel">
        <div class="webview-bar">
          <div class="row">
            <strong>${esc(s.active ? s.active.broadcasterName : "Player")}</strong>
            ${s.active ? `<span class="badge live">${esc(s.active.kind)}</span>` : ""}
            ${s.active ? `<span class="muted">${fmtSec(s.elapsedSec)} / ${fmtSec(targetSec)}</span>` : ""}
          </div>
          <div class="row nowrap">
            ${s.active ? `<button class="btn secondary sm" data-action="toggle-timer">${s.timerRunning ? "Pause" : "Resume"}</button>` : ""}
            ${s.active ? `<button class="btn secondary sm" data-action="skip-session">Next</button>` : ""}
            ${s.active ? `<button class="btn secondary sm" data-action="save-active">Save</button>` : ""}
            <button class="btn danger sm" data-action="close-viewer">Close Player</button>
          </div>
        </div>
        <div id="webview-slot" class="webview-slot"></div>
      </div>
    `;
  }

  function render() {
    const root = document.getElementById("app");
    if (!snap) return;

    const isEmbeddedView = activeTab === "login" || activeTab === "player";
    let mainHtml = "";
    if (activeTab === "login") {
      mainHtml = renderLoginView();
    } else if (activeTab === "player") {
      mainHtml = renderPlayerView(snap);
    } else {
      let body = "";
      if (activeTab === "home") body = renderHome(snap);
      else if (activeTab === "live") body = renderLive(snap);
      else if (activeTab === "vods") body = renderVods(snap);
      else if (activeTab === "channels") body = renderChannels(snap);
      else if (activeTab === "last24h") body = renderLast24h(snap);
      else if (activeTab === "history") body = renderHistory(snap);
      else body = renderSettings(snap);
      mainHtml = `<main class="content" id="main-scroll">${body}</main>`;
    }

    const notifBellHtml = `
      <button class="notif-btn" data-action="toggle-notifs" title="Notifications">
        🔔
        ${unreadNotifs > 0 ? `<span class="notif-dot">${unreadNotifs > 9 ? "9+" : unreadNotifs}</span>` : ""}
      </button>
    `;

    const liveCount = snap.channels.filter((c) => c.liveStatus === "Live").length;
    const pageMeta = {
      home: { title: "Home", sub: `${snap.liveQueue.length} live queued · ${snap.vodQueue.length} VODs queued` },
      live: { title: "Currently Live", sub: `${liveCount} monitored channel(s) live right now` },
      vods: { title: "Latest VODs", sub: `${snap.vods.length} fetched VOD(s)` },
      channels: { title: "Channels", sub: `${snap.channels.filter((c) => c.enabled).length} active · ${snap.channels.filter((c) => !c.enabled).length} disabled` },
      last24h: { title: "Last 24 Hours", sub: `${(snap.streamEvents || []).length} stream event(s) recorded` },
      history: { title: "Playback History", sub: `${snap.history.length} past session(s)` },
      settings: { title: "Settings", sub: `Twitch Stream Queue v${snap.appVersion}` },
      player: { title: "Player", sub: snap.active ? `${snap.active.broadcasterName} (${snap.active.kind})` : "Embedded Twitch player" },
      login: { title: "Sign In", sub: "Connect your Twitch account" },
    };
    const meta = pageMeta[activeTab] || pageMeta.home;

    const navItem = (id, ico, label, countHtml = "") => `
      <button class="side-tab ${activeTab === id ? "active" : ""}" data-tab="${id}" title="${esc(label)}">
        <span class="nav-ico">${ico}</span>
        <span class="nav-label">${esc(label)}</span>
        ${countHtml}
      </button>
    `;

    const sideAccountHtml = snap.account
      ? `
        <div class="side-account">
          <div class="side-account-row">
            <div class="side-account-user">
              <span class="ok-dot"></span>
              <span class="ellipsis">@${esc(snap.account.login)}</span>
            </div>
            <span class="muted">Twitch</span>
          </div>
          <button class="btn secondary xs full" data-action="disconnect">Sign out</button>
        </div>
      `
      : snap.loginOpen || snap.deviceCode
      ? `
        <div class="side-account">
          <div class="side-account-row">
            <span class="badge warn">${snap.deviceCode ? esc(snap.deviceCode.userCode) : "Signing in…"}</span>
          </div>
          <button class="btn secondary xs full" data-action="cancel-login">Cancel</button>
        </div>
      `
      : `
        <div class="side-account">
          <div class="side-account-row">
            <div class="side-account-user">
              <span class="off-dot"></span>
              <span class="muted">Not connected</span>
            </div>
          </div>
          <button class="btn xs full" data-action="global-login">Sign in</button>
        </div>
      `;

    root.innerHTML = `
      <aside class="sidebar ${sidebarCollapsed ? "collapsed" : ""}">
        <div class="sidebar-head">
          <div class="brand-row">
            <span class="brand-logo">▶</span>
            <span class="sidebar-brand">Stream Queue</span>
          </div>
          <button class="icon-btn" data-action="toggle-sidebar" title="${sidebarCollapsed ? "Expand sidebar" : "Collapse sidebar"}">◧</button>
        </div>
        <div class="nav-section-label">Workspace</div>
        <nav class="side-nav">
          ${navItem("home", "🏠", "Home")}
          ${navItem("live", "🔴", "Live", liveCount > 0 ? `<span class="tab-count">${liveCount}</span>` : "")}
          ${navItem("vods", "🎞", "VODs", snap.vods.length > 0 ? `<span class="badge">${snap.vods.length}</span>` : "")}
          ${snap.viewerOpen ? navItem("player", "▶", "Player") : ""}
          ${snap.loginOpen ? navItem("login", "🔑", "Sign In") : ""}
          ${navItem("channels", "📺", "Channels")}
          ${navItem("last24h", "🕒", "Last 24h")}
          ${navItem("history", "📜", "History")}
        </nav>
        <div class="sidebar-footer">
          ${sideAccountHtml}
          <div class="side-divider"></div>
          ${navItem("settings", "⚙", "Settings")}
        </div>
      </aside>
      <div class="main-shell">
        <header class="topbar">
          <div class="page-head">
            <span class="page-title">${esc(meta.title)}</span>
            <span class="page-sub">${esc(meta.sub)}</span>
          </div>
          <div class="global-auth">
            ${notifBellHtml}
          </div>
        </header>
        ${mainHtml}
      </div>
    `;

    if (isEmbeddedView) {
      requestAnimationFrame(syncEmbeddedWebviews);
    } else {
      syncEmbeddedWebviews();
    }
  }

  document.addEventListener("click", async (ev) => {
    // Close Notification Center when clicking anywhere outside it (and not on the bell button)
    if (
      notifOpen &&
      !ev.target.closest("#notif-center") &&
      !ev.target.closest('[data-action="toggle-notifs"]')
    ) {
      notifOpen = false;
      renderNotifCenterOnly();
      syncEmbeddedWebviews();
    }

    const dismissEl = ev.target.closest("[data-dismiss-toast]");
    if (dismissEl) {
      const id = Number(dismissEl.dataset.dismissToast);
      activeToasts = activeToasts.filter((t) => t.id !== id);
      renderToastsOnly();
      return;
    }

    const eventFilterBtn = ev.target.closest("[data-event-filter]");
    if (eventFilterBtn) {
      eventFilter = eventFilterBtn.dataset.eventFilter;
      preserveAndRender();
      return;
    }

    const filterBtn = ev.target.closest("[data-history-filter]");
    if (filterBtn) {
      historyFilter = filterBtn.dataset.historyFilter;
      preserveAndRender();
      return;
    }

    const tabBtn = ev.target.closest("[data-tab]");
    if (tabBtn) {
      activeTab = tabBtn.dataset.tab;
      notifOpen = false;
      renderNotifCenterOnly();
      renderToastsOnly();
      render();
      return;
    }

    const btn = ev.target.closest("[data-action]");
    if (!btn || !snap) return;
    const action = btn.dataset.action;

    if (action === "toggle-sidebar") {
      sidebarCollapsed = !sidebarCollapsed;
      preserveAndRender();
      setTimeout(syncEmbeddedWebviews, 200);
      return;
    }
    if (action === "minimize-bg") {
      safeInvoke("minimize_to_background");
      return;
    }
    if (action === "skip-vod") {
      safeInvoke("skip_vod_item", { id: btn.dataset.id });
      return;
    }
    if (action === "remove-vod") {
      safeInvoke("remove_vod_item", { id: btn.dataset.id });
      return;
    }
    if (action === "remove-fetched-vod") {
      safeInvoke("remove_fetched_vod", { vodId: btn.dataset.id });
      return;
    }
    if (action === "queue-all-24h") {
      safeInvoke("queue_all_last_24h");
      return;
    }
    if (action === "catch-up-24h") {
      safeInvoke("collect_missed_vods_24h");
      return;
    }
    if (action === "clear-dismissed") {
      safeInvoke("clear_dismissed");
      return;
    }
    if (action === "toggle-notifs") {
      notifOpen = !notifOpen;
      if (notifOpen) unreadNotifs = 0;
      renderNotifCenterOnly();
      syncEmbeddedWebviews();
      preserveAndRender();
      return;
    }
    if (action === "clear-notifs") {
      notifications = [];
      unreadNotifs = 0;
      renderNotifCenterOnly();
      preserveAndRender();
      return;
    }
    if (action === "close-viewer") safeInvoke("close_twitch_viewer");
    else if (action === "global-login") {
      if ((clientIdDraft || snap.settings.twitchClientId || "").trim()) {
        saveSettingsPatch({ twitchClientId: clientIdDraft || snap.settings.twitchClientId, redirectUri: redirectUriDraft });
        setTimeout(() => safeInvoke("start_device_login"), 50);
      } else {
        activeTab = "home";
        render();
        requestAnimationFrame(() => document.getElementById("dash-client-id")?.focus());
      }
    } else if (action === "start-redirect-login") {
      saveSettingsPatch({ twitchClientId: clientIdDraft, redirectUri: redirectUriDraft });
      setTimeout(() => safeInvoke("start_redirect_login"), 50);
    } else if (action === "start-login") {
      saveSettingsPatch({ twitchClientId: clientIdDraft });
      setTimeout(() => safeInvoke("start_device_login"), 50);
    } else if (action === "copy-redirect") {
      navigator.clipboard?.writeText(snap.settings.redirectUri || redirectUriDraft).catch(() => {});
      pushNotification("Redirect URL copied to clipboard.");
    } else if (action === "cancel-login") safeInvoke("cancel_device_login");
    else if (action === "open-url") safeInvoke("open_external_url", { url: btn.dataset.url });
    else if (action === "toggle-timer") safeInvoke("toggle_timer");
    else if (action === "skip-session") safeInvoke("skip_session");
    else if (action === "stop-session") safeInvoke("stop_session");
    else if (action === "start-queue") safeInvoke("start_queue");
    else if (action === "save-active" && snap.active) {
      safeInvoke("save_bookmark", {
        kind: snap.active.kind,
        broadcasterId: snap.active.broadcasterId,
        broadcasterName: snap.active.broadcasterName,
        broadcasterLogin: snap.active.broadcasterLogin,
        title: snap.active.title,
        url: snap.active.url,
      });
    } else if (action === "add-channel") {
      const input = channelInputDraft;
      channelInputDraft = "";
      safeInvoke("add_channel", { input });
    } else if (action === "import-followed") {
      if (importingFollows) return;
      importingFollows = true;
      preserveAndRender();
      await Promise.all([
        safeInvoke("import_followed"),
        new Promise((r) => setTimeout(r, 800)),
      ]);
      importingFollows = false;
      preserveAndRender();
    } else if (action === "refresh-status") {
      // Animated delay before starting live check + keeps spinner visible cleanly
      if (checkingLive) return;
      checkingLive = true;
      preserveAndRender();
      await new Promise((r) => setTimeout(r, 900));
      await safeInvoke("refresh_live_statuses");
      await new Promise((r) => setTimeout(r, 400));
      checkingLive = false;
      preserveAndRender();
    } else if (action === "watch-channel") safeInvoke("watch_channel", { id: btn.dataset.id });
    else if (action === "queue-channel") safeInvoke("queue_channel", { id: btn.dataset.id });
    else if (action === "toggle-channel") safeInvoke("toggle_channel_enabled", { id: btn.dataset.id });
    else if (action === "watch-vod") safeInvoke("watch_vod", { vodId: btn.dataset.id });
    else if (action === "remove-channel") safeInvoke("remove_channel", { id: btn.dataset.id });
    else if (action === "load-vods") await invoke("load_channel_vods", { channelId: btn.dataset.id, count: Math.max(1, Math.min(100, Number(vodCountDraft) || 1)) });
    else if (action === "queue-event") safeInvoke("queue_stream_event", { eventId: btn.dataset.id });
    else if (action === "save-channel") {
      const ch = snap.channels.find((c) => c.id === btn.dataset.id);
      if (ch) {
        safeInvoke("save_bookmark", {
          kind: "Live",
          broadcasterId: ch.broadcasterId,
          broadcasterName: ch.displayName,
          broadcasterLogin: ch.loginName,
          title: ch.streamTitle || "Live Stream",
          url: `https://www.twitch.tv/${ch.loginName}`,
        });
      }
    } else if (action === "launch-item") {
      safeInvoke("launch_queue_item", { id: btn.dataset.id, source: btn.dataset.source });
    } else if (action === "remove-item") {
      safeInvoke("remove_queue_item", { id: btn.dataset.id, source: btn.dataset.source });
    } else if (action === "queue-vod") safeInvoke("queue_vod", { vodId: btn.dataset.id });
    else if (action === "save-vod") {
      const v = snap.vods.find((x) => x.id === btn.dataset.id);
      if (v) {
        safeInvoke("save_bookmark", {
          kind: "VOD",
          broadcasterId: v.broadcasterId,
          broadcasterName: v.broadcasterName,
          broadcasterLogin: v.broadcasterLogin,
          title: v.title,
          url: v.url,
        });
      }
    } else if (action === "open-saved") safeInvoke("open_saved_stream", { id: btn.dataset.id });
    else if (action === "remove-saved") safeInvoke("remove_saved_stream", { id: btn.dataset.id });
    else if (action === "check-updates") {
      if (checkingUpdates) return;
      checkingUpdates = true;
      preserveAndRender();
      saveSettingsPatch({ githubRepo: githubRepoDraft });
      await new Promise((r) => setTimeout(r, 300));
      await safeInvoke("check_for_updates");
      checkingUpdates = false;
      preserveAndRender();
    } else if (action === "apply-update") {
      if (applyingUpdate) return;
      applyingUpdate = true;
      preserveAndRender();
      await safeInvoke("apply_update");
      applyingUpdate = false;
      preserveAndRender();
    } else if (action === "disconnect") safeInvoke("disconnect_twitch");
    else if (action === "clear-all") safeInvoke("clear_all_data");
  });

  document.addEventListener("input", (ev) => {
    const id = ev.target.id;
    if (id === "channel-input") channelInputDraft = ev.target.value;
    else if (id === "vod-count-input") vodCountDraft = Math.max(1, Math.min(100, Number(ev.target.value) || 1));
    else if (id === "dash-client-id" || id === "settings-client-id") {
      clientIdDraft = ev.target.value;
      saveSettingsPatch({ twitchClientId: clientIdDraft });
    } else if (id === "settings-redirect-uri") {
      redirectUriDraft = ev.target.value;
      saveSettingsPatch({ redirectUri: redirectUriDraft });
    } else if (id === "settings-repo") {
      githubRepoDraft = ev.target.value;
      saveSettingsPatch({ githubRepo: githubRepoDraft });
    } else if (id === "settings-token") {
      githubTokenDraft = ev.target.value;
      saveSettingsPatch({ githubToken: githubTokenDraft });
    }
  });

  document.addEventListener("change", (ev) => {
    const id = ev.target.id;
    if (id === "toggle-monitoring") safeInvoke("set_monitoring", { enabled: ev.target.checked });
    else if (id === "toggle-auto-vod") saveSettingsPatch({ autoPlayCatchUpVods: ev.target.checked });
    else if (id === "opt-auto-start") saveSettingsPatch({ autoStartQueue: ev.target.checked });
    else if (id === "opt-auto-vod") saveSettingsPatch({ autoPlayCatchUpVods: ev.target.checked });
    else if (id === "opt-destroy-idle") saveSettingsPatch({ destroyViewerWhenIdle: ev.target.checked });
    else if (id === "opt-close-to-tray") saveSettingsPatch({ closeToTray: ev.target.checked });
    else if (id === "opt-auto-collect-vods") saveSettingsPatch({ autoCollectMissedVods: ev.target.checked });
    else if (id === "opt-beta") saveSettingsPatch({ betaChannel: ev.target.checked });
    else if (id === "opt-duration") saveSettingsPatch({ defaultDurationMinutes: Number(ev.target.value) || 15 });
    else if (id === "opt-poll") saveSettingsPatch({ pollingIntervalSeconds: Number(ev.target.value) || 60 });
  });

  function applySnapshot(next) {
    const first = !snap;
    snap = next;

    if (next.statusMsg && next.statusMsg !== lastStatusMsg) {
      lastStatusMsg = next.statusMsg;
      if (!first) pushNotification(next.statusMsg);
    }

    if (next.loginOpen && !prevLoginOpen) activeTab = "login";
    else if (!next.loginOpen && prevLoginOpen && activeTab === "login") activeTab = "home";

    if (next.viewerOpen && !prevViewerOpen) {
      activeTab = "player";
      renderToastsOnly();
    } else if (!next.viewerOpen && prevViewerOpen && activeTab === "player") {
      activeTab = "home";
      renderToastsOnly();
    }

    prevLoginOpen = !!next.loginOpen;
    prevViewerOpen = !!next.viewerOpen;

    if (first || (document.activeElement?.id !== "dash-client-id" && document.activeElement?.id !== "settings-client-id")) {
      clientIdDraft = next.settings.twitchClientId || "";
    }
    if (first || document.activeElement?.id !== "settings-redirect-uri") {
      redirectUriDraft = next.settings.redirectUri || "http://localhost:17563/callback";
    }
    if (first || document.activeElement?.id !== "settings-repo") {
      githubRepoDraft = next.settings.githubRepo || "";
    }
    if (first || document.activeElement?.id !== "settings-token") {
      githubTokenDraft = next.settings.githubToken || "";
    }
    preserveAndRender();
  }

  listen("state-updated", (event) => applySnapshot(event.payload));
  invoke("get_snapshot").then(applySnapshot).catch((e) => console.error(e));
})();
