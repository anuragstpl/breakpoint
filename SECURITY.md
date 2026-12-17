# Security policy

Breakpoint controls the mouse and keyboard and sends screenshots to a model provider, so security
problems matter. Thank you for reporting them responsibly.

## Reporting a vulnerability

Please **don't open a public issue**. Use GitHub's private reporting instead: on this repository, go to
**Security → Report a vulnerability**.

Include what you found, how to reproduce it, and what an attacker could do with it. You should get a reply
within a week.

## What counts

For example:

- a web page, document or other on-screen content that makes the agent act against the user's wishes
  (prompt injection that gets past the review step),
- a sensitive action (send, pay, delete, …) that runs without review when review is on,
- API keys or other secrets leaking to logs, files, screenshots or the network,
- password fields being read or sent to the model,
- ways for other programs on the computer to control Breakpoint without the user.

## Supported versions

Fixes go into the latest release. Please check the issue still exists there before reporting.
