# Security

Please report problems privately through GitHub: **Security → Report a vulnerability**.

What protects a set-up:

- The local port listens on this computer only. Outside access goes through your tunnel.
- Cloudflare Access should stand in front (see the [Linux guide](linux.md)).
- Passwords are stored as scrypt hashes. Authenticator codes are optional and work once.
- Repeated wrong sign-ins are blocked. Cookies are HttpOnly and SameSite=Strict, and requests from other sites are refused.
- Tally runs as an ordinary user, not root.

Known limits: signed-in users share one Windows environment and aren't isolated from each other. Anyone who can use Docker on the host can read everything.
