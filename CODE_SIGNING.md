# Code signing policy

**Skyjet is not signed yet.** No release carries a signature, and Skyjet has no certificate. Windows therefore warns you when you open the installer.
Until that changes, compare the installer's SHA-256 with `SHA256SUMS.txt` on the [release page](https://github.com/318Aryan/skyjet/releases).

We want to sign releases through SignPath Foundation, which does this for open-source projects. If they accept Skyjet, this page and the release notes will say from which version on, and this will apply:

> Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org)

Windows will then show SignPath Foundation as the publisher. A file that claims to be a signed Skyjet before this page says so is not from us.

## What will be signed

- Only the Skyjet program and installer, built by [GitHub Actions](.github/workflows/release.yml) from the source in this repository.
- Every release is approved by hand before it is signed.
- Programs of others, such as Claude Code, Codex and WebView2, and the speech models are not signed by us. They are not in the installer.

## Who does what

| Role | Who |
|---|---|
| Author: may change the code | [The repository's owner](https://github.com/318Aryan) |
| Reviewer: checks every change sent by others | [The repository's owner](https://github.com/318Aryan) |
| Approver: says yes to each signing | [The repository's owner](https://github.com/318Aryan) |

## Privacy

[PRIVACY.md](PRIVACY.md) says what leaves your PC, to whom, and how to turn it off.

## Something wrong?

If a file that claims to be Skyjet looks wrong, tell us as described in [SECURITY.md](SECURITY.md).
