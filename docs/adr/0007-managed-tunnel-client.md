# ADR 7: WebGBT runs OpenAI's tunnel client itself

**Status:** accepted, 2026-12-30

**Context.** The direct ChatGPT connection needed five manual steps with OpenAI's `tunnel-client`: download, environment variable, profile, a second window, and a restart whenever something stopped. That is too much for something used every day.

**Decision.** The console asks for the tunnel ID and the key once. WebGBT then fetches one fixed version of OpenAI's client from its GitHub release, compares the SHA-256 that is written in our source, starts it, reads its documented health report and restarts it when it ends. The system's own `curl` does the download, so WebGBT gains no TLS stack. On macOS, where OpenAI asks users to install with Homebrew, WebGBT uses the installed client and downloads nothing. A client already on `PATH` or named in the settings is used as well.

The client talks to the HTTP port instead of starting `webgbt stdio`. That is one process less, and OpenAI's client supports only one stdio instance for each tunnel.

**Consequences.** We must raise the pinned version ourselves. The only outgoing requests WebGBT causes are this download and OpenAI's client.

**Rejected.** Writing our own client for OpenAI's documented tunnel protocol: less to download, but a second implementation of a protocol that still changes, which we could not test. A public HTTPS address through a third-party tunnel: ChatGPT can only protect that with OAuth or a secret in the address, and free addresses change at every start.
