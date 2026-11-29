# Hosted: `azazel serve`

`azazel serve` runs the server of [`azazel remote`](remote.md) as a program for a machine nobody sits at: a
VPS, a home server or a container. Instead of single-use pairing links there is one account with a user name
and a password. A signed-in browser is the owner: it may do what the terminal could, including shell commands,
files and the folders under `[serve] workspaces` and the projects sessions have worked in. No other folder of the
machine can be started in; a project there that is not [trusted](remote.md#starting-a-session-from-the-browser) is
started only when the request confirms it with `trust: true`.

This page covers the server and its account. The web page's sign-in form, the container image and its compose
file come later; until then sign in with `POST /api/login` ([routes](remote.md#routes)).

## Starting it

```sh
AZAZEL_ADMIN_USER=owner AZAZEL_ADMIN_PASSWORD='a long password' azazel serve
```

It prints `listening on http://127.0.0.1:7420` and serves until Ctrl-C or SIGTERM. Background sessions the
page started keep running; `azazel ps` lists them.

| Flag | Does |
|---|---|
| `--bind ADDRESS` | The address to listen on, over `[serve] bind` (`127.0.0.1` by default) |
| `--port N` | The port, over `[serve] port` (7420; 0 lets the system choose) |
| `--insecure-http` | Allow a non-loopback address over plain HTTP |

### Plain HTTP is refused off the loopback

A password must not cross a network in clear text. `azazel serve` refuses to listen on an address other than
127.0.0.1 or ::1 unless one of these is true, and its message names them:

- `[serve] tls_cert` and `tls_key` are set (PEM files): the server speaks HTTPS itself.
- `[serve] public_url` starts with `https://`: a reverse proxy with HTTPS is in front of it. With no certificate of its own the server then also needs `[serve] trusted_proxies` (below) and refuses to start without it: otherwise every client looks like the proxy, and somebody guessing the password would lock the owner out.
- `--insecure-http` is given, for a network you trust.

Whatever the way, a bind beyond the loopback also needs `[serve] public_url`: the server checks the `Host` and
`Origin` of requests against that name and refuses to start without one. With `public_url` set, it is the only
origin a browser may use; the loopback hosts stay for `/health` and the person at the machine. Leave the port
out of `public_url` when it is 443 (https) or 80 (http), as browsers do. With `tls_cert` and `tls_key` and no
`public_url` on a loopback address, the server accepts the `https://` form of its own address.

### Behind a reverse proxy

Set `public_url` to the address people use and `trusted_proxies` to the address or range of the proxy
(`172.18.0.0/16`). The server believes `X-Forwarded-For` and `X-Forwarded-Proto` only from those peers, so the
limits on sign-in count the real client, and it never reads `X-Forwarded-Host`: the host and origin it accepts
come from `public_url` alone. These settings, `bind`, `tls_cert`, `tls_key` and `workspaces` can be set by a
trusted project only.

## The account

There is one account. It is created at start from `AZAZEL_ADMIN_USER` and `AZAZEL_ADMIN_PASSWORD`, or the first
line of the file named by `AZAZEL_ADMIN_PASSWORD_FILE` (for Docker secrets), only when none exists. Once it
does, changing the variables changes nothing. The password has 12 to 256 characters. Without an account
the server does not start and says which variables to set. Prefer `AZAZEL_ADMIN_PASSWORD_FILE`: an environment
variable shows in `docker inspect` and to anything that can read the process's environment. Setting both the
password and the file is refused. The three variables are not passed on to the sessions the server starts, so
the commands an agent runs do not inherit them. That is not a wall: a session runs as the server's user, so
it can read the files that user can read (and `/proc/<pid>/environ` of the server on Linux). Do not reuse
this password anywhere else, and prefer `AZAZEL_ADMIN_PASSWORD_FILE` with a file that the server deletes
after it starts or that is mounted read-only where only the server needs it.

The account and its sessions are two files, `account.json` and `sessions.json`, under `<home>/serve/`, readable
by their owner only (on Unix; Windows has no owner-only file mode, so protect the directory with its folder
permissions). The password is stored as argon2id; a session token is stored only as its SHA-256. Every change of
the two files is made under a lock file (`lock`, beside them), so `azazel serve password` or a second server
never loses another process's write.

| Command | Does |
|---|---|
| `azazel serve password` | Reads a new password from the first line of standard input and signs every session out; in a container, `docker exec -i <name> azazel serve password` |
| `azazel serve sessions` | Lists the signed-in sessions |
| `azazel serve sessions --revoke-all` | Signs every session out; a running server notices within a few seconds and closes their sockets |

A session lasts `[serve] session_days` (30, at most 365) after its last use. Use moves the end forward at most once a day and at least twice in a lifetime, and the server sends the cookie again with the new lifetime; an open socket follows the new end, but traffic on a socket is not a use: a session that only keeps a socket open ends on schedule, and the page's requests are what extend it. Changing the password from the page signs every session out and gives the page that asked a new one; `azazel serve password` signs all out. The page's password change and session list use
the account routes in [remote](remote.md#routes).

## Limits on guessing

- 5 sign-in attempts a minute per client address (an IPv6 client counts as its /64). Checking the old
  password when you change it counts against the same limits as a sign-in.
- After 10 failures in a row from one address, that address is turned away for 15 minutes. The account itself
  is never locked, so somebody guessing cannot keep you out.
- At most 64 connections at once from one client address (an IPv6 client counts as its /64, a proxy of yours is not counted), and 1024 in all; an open WebSocket counts as a connection.
- A connection whose client does not read what the server wrote is dropped after 30 seconds, so a client that asks and never reads cannot hold a place.
- At most 4 passwords are checked at once, whoever asks, so a flood of guesses cannot use up the machine's memory.
- A wrong user name and a wrong password get the same answer, and the password is checked either way.

Every request that changes something must say where it comes from with `Origin` (a program that sends a Bearer
token needs none), and so must every WebSocket upgrade.

## Updating

`azazel update` is refused when `AZAZEL_IN_CONTAINER` is set: pull the new image and start it again.

## Settings

The `[serve]` keys are in [configuration](configuration.md#features).

