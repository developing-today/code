# Google sign-in in ID Launchpad

People opening Chat should be able to find Sign in immediately and use a Google account on Android. A separate browser session alone does not give the player a session. Retain the device key and saves across every account change.

## Approach

Put Sign in on the native home screen and in hosted apps. Start Android Credential Manager from an explicit Google action. Ask the Launchpad Worker for the web client ID and a fresh nonce. Redeem the account picker’s ID token over a fixed HTTPS connection. Install only the validated Launchpad session cookie in WebView and confirm the account on the server. Keep the token out of page scripts, intents, storage and logs. Cancel stale results and keep an existing account intact on failure. Allow a separately configured Android presenter while still requiring the exact web audience, signature, issuer, expiry and nonce.

Keep explicit browser approval for existing APKs and devices without a working Google provider. Preserve its opaque ticket through listing changes and retries. Let the user choose another browser account before entering the code. Keep device sign-in, reviewed links and switching available as independent choices.

## Verified when

Fleet runs Android protocol and routing tests, builds the release APK, exercises the Worker against signed test credentials and runs a mobile browser against a disposable Worker. Check a lost query, an existing browser login, the six-digit prompt, session isolation and recovery. Verify package name and signing certificate against 0.3 before shipping. Live provider acceptance additionally requires a Google account on a device with the release signing registration. Report that separately.
