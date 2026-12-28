# Security

Please report problems privately through GitHub: **Security → Report a vulnerability**.

What protects a set-up:

- The local port listens on this computer only. Outside access goes through your tunnel.
- Cloudflare Access should stand in front (see the [Linux guide](linux.md)).
- Passwords are stored as scrypt hashes. Authenticator codes are optional and work once.
- Repeated wrong sign-ins are blocked. Cookies are HttpOnly and SameSite=Strict, and requests from other sites are refused.
- In the desktop app only an admin can change users, folders and settings, or stop the server. It locks itself after 10 minutes without use.
- Tally runs as an ordinary user, not root.

Known limits: signed-in users share one Windows environment and aren't isolated from each other. Anyone who can use Docker on the host can read everything. The lock of the desktop app doesn't protect against someone who uses the same Windows or Linux account: they can reach the files and commands behind it.
