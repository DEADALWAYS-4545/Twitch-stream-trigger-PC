# Twitch Login Setup Guide

Twitch Stream Queue PC uses your own **Twitch Public Client ID** — **no Client Secret** and **no Twitch password** are ever entered or stored in the app.

---

## 1. Create a Twitch Developer Application (One-Time)

1. Go to the [Twitch Developer Console](https://dev.twitch.tv/console/apps) and sign in with your Twitch account.
2. Click **Register Your Application**.
3. Fill in:
   - **Name:** `Twitch Stream Queue PC` (any unique name works).
   - **OAuth Redirect URLs:** `http://localhost` (Twitch requires a value in the form).
   - **Category:** `Application Integration` (or `Other`).
   - **Client Type:** **Public** *(important — do not pick Confidential)*.
4. Click **Create**.
5. Open your new app (`Manage`) and copy the **Client ID**.
   - **Do NOT** generate or paste a Client Secret.

Your **Public Client ID never expires** — set it up once and reuse it forever.

---

## 2. Sign In Inside the App

1. Open **Twitch Stream Queue PC**.
2. Paste your **Client ID** on the **Home** screen (or under **Settings → Twitch Setup**).
3. Click **Stay Signed In (Recommended)** (or **Sign in** in the bottom-left account box).
4. Your default browser opens Twitch's authorization page — enter the short code shown in the app and click **Authorize**.

The app automatically renews your session in the background using Twitch's refresh token, so you **stay signed in** until you sign out or revoke access in Twitch settings.

---

## 3. Permissions & Data Storage

- **Requested Scope:** `user:read:follows` (read-only access to import your followed channels).
- **Local Storage:** Tokens and settings are stored locally on your PC at:
  ```text
  %APPDATA%\com.twitchstreamqueue.pc\state.json
  ```
- **Sign Out:** Click **Sign out** in the bottom-left account box (or **Settings → Account & Local Data → Sign out**) to clear your session.

---

## 4. Troubleshooting

| Issue | Fix |
| --- | --- |
| **Device code failed (HTTP 400)** | Double-check that your **Client ID** has no extra spaces and Client Type is **Public**. |
| **Authorization denied or expired** | Click **Sign in** again and complete the code prompt in your browser. |
| **Session revoked** | Click **Sign out** in the app and sign back in. |
