# Sign releases in a job of their own, as UCS Care Group Limited

Windows builds are signed through Azure Artifact Signing, in a job that waits for approval and
never runs `cargo`. Building runs code from every dependency, so a job that builds must not be
able to sign. The publisher is UCS Care Group Limited, the same as MailCraft, because that signing
account already exists; Paramaxis signs in with an app registration of its own, so its access can
be withdrawn without affecting other products.

## Considered options

- **Build and sign in one job.** Shorter, but a bad dependency could sign anything.
- **Share MailCraft's app registration.** Less to set up, but withdrawing one would stop both.
- **Leave Windows unsigned.** Windows would warn that the publisher is unknown.

## Consequences

- Windows shows UCS Care Group Limited, not UCS Labs, as the publisher. Changing it later means
  Windows meets a publisher it has not seen for Paramaxis before.
- The Mac build has no Developer ID until there is an Apple Developer account.
