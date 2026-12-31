# ADR 11: Following the clipboard, for chats without a connection

**Status:** accepted, 2026-12-31

**Context.** Several chats cannot connect to a local program at all. Gemini's website takes custom connections only from adults in the US, in English. What is left is copy and paste, with five steps for each round: copy the answer, switch to the page, paste, approve, copy the result, go back. Reading or typing into the provider's page is forbidden to programs ([ADR 2](0002-no-page-automation.md)).

**Decision.** The user can switch on "follow the clipboard". WebGBT then looks at the clipboard of the computer. When it finds a request, it runs it and puts the result there. A round is two steps: press the copy button of the chat's code block, then paste.

- **A person still carries every message.** WebGBT does not touch the provider's page.
- **Only requests with this computer's code count.** The starting message contains a random code and asks the chat to put it into each block. A web page that writes to the clipboard does not know it. Everything else on the clipboard is ignored, and neither kept nor logged.
- **What the user copied in the meantime is not overwritten.** The result then waits on the page, with a button to copy it.
- Requests ask for approval as usual. With full access ([ADR 9](0009-full-access.md)) they run at once.
- Off by default.

Batches ([ADR 10](0010-parallel-agent.md)) matter most here: one round can do twenty things.

**Consequences.** One more dependency, `arboard`, to reach the clipboard of each system. On Linux without a desktop there is no clipboard, and the page says so.

**Rejected.** A browser extension that reads the page. A global shortcut that pastes: it would type into the provider's page.
