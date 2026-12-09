---
type: gotcha
title: Proxy URLs leak through parser errors; Windows sockets slow fake-server tests
description: Port/host parse errors quote parts of a password; refused connects take 2 s on Windows
---

# Proxy URLs and Windows sockets

**Parser errors quote credentials.** Python's `urlsplit`, httpx and `ipaddress` quote the bad port or host in their messages. In a proxy URL, a password holding `/`, `?`, `#` or `[ ]` ends the authority early, so the "port" or "host" they quote is part of the password (`http://user:ab/cd@proxy:8080` gives the port `ab`). The Rust port keeps the words and drops the quoted value. The golden (`tests/golden/proxy_golden.py`) normalises Python's text the same way. A new parser of untrusted URLs gets test cases with those characters in the password (found in U0 review: S1, S2).

**Never `expect` on a check made over a different slice.** The bracket check looked at the whole netloc, but the split ran after the last `@`. A password holding brackets then made the code panic. Check and split the same text.

**Windows fake-server tests run slowly unless:**
- A refused connection to `127.0.0.1:<closed port>` takes about 2 s on Windows. Use a listener that accepts and hangs up instead.
- If a fake HTTP server closes a socket that still has unread request body, Windows sends RST, and the client sees a connection error and retries (the Anthropic SDK waits about 0.5 s between tries). Read the body before closing.
- A test that hits either case pays the cost on every run: `proxy_key_not_logged` dropped from 208 s to 20 s once both were fixed.

**Code that reads the machine's proxy.** `from_env()` and `Proxies::system()` read the real environment and registry. Tests that start `mt-cli` remove the `*_PROXY` variables and set `NO_PROXY=*`. Any other test builds `Proxies::fixed(...)` or uses the empty `Default`.
