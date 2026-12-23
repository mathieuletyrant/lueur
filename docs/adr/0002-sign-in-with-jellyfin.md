# Signing in goes through Jellyfin, and is off by default

Whoever opens the UI can change every setting, including the address lueur sends its Jellyfin admin key to. On a shared network that is worth a sign-in. lueur asks Jellyfin to check the name and password instead of keeping accounts of its own: everyone who watches already has one, and Jellyfin knows who is an admin. It stays off by default, so an existing setup, or one behind Umbrel's `app_proxy`, sees no change.

## Consequences

- Turning it on needs a Jellyfin admin signed in, so nobody locks themselves out. With Jellyfin down nobody new can sign in; the way back is `"login": { "enabled": false }` in `lueur.json` and a restart.
- lueur keeps no password. It gives the token Jellyfin answers with back at once, and holds sessions in memory: a restart signs everyone out.
- A signed-in user is looked up in Jellyfin again every 5 minutes: deleted, disabled or no longer an admin there, it is the same here. While Jellyfin is down, sessions go on.
- The guard sits on every API route. Restricted users get a short list of them, so a new route stays closed to them until it is added there.
- Full access stops at the sign-in settings and at Jellyfin's address and key: with those, any user could become an admin.
