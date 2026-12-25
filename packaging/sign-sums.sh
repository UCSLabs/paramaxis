#!/usr/bin/env bash
# Signs a release's SHA256SUMS.txt with Paramaxis's own release key, as
# SHA256SUMS.txt.sig beside it: an ed25519 signature of the file, in base64.
# Anyone can check it with OpenSSL 3 and the public key in
# packaging/release-key.pem (docs/releasing.md says how).
#
#   PARAMAXIS_RELEASE_KEY=… packaging/sign-sums.sh <folder with SHA256SUMS.txt>
#
# The key is the private key in base64 DER (PKCS#8), as
#   openssl genpkey -algorithm ed25519 -outform DER | base64
# writes it, and a secret of the `release` environment. It comes in through the
# environment only, goes to OpenSSL through a pipe and is never written to a
# file. Without it there is no .sig, that is said, and the release goes on.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
public="$root/packaging/release-key.pem"
dir="${1:?usage: packaging/sign-sums.sh <folder with SHA256SUMS.txt>}"
sums="$dir/SHA256SUMS.txt"
[[ -f "$sums" ]] || { echo "::error::$sums is not there"; exit 1; }
rm -f "$sums.sig"
if [[ -z "${PARAMAXIS_RELEASE_KEY:-}" ]]; then
  echo "::warning::PARAMAXIS_RELEASE_KEY is not set, so the checksums are not signed (no SHA256SUMS.txt.sig)"
  exit 0
fi
[[ -s "$public" ]] || { echo "::error::$public is not there: nobody could check the signature"; exit 1; }
openssl version | grep -Eq '^OpenSSL [3-9]\.' || { echo "::error::signing needs OpenSSL 3"; exit 1; }

key() { printf '%s' "$PARAMAXIS_RELEASE_KEY" | tr -d '[:space:]' | base64 -d; }
# It must be an ed25519 key, and the one whose public half is in the repository.
mine="$(key | openssl pkey -inform DER -pubout 2>/dev/null || true)"
if [[ "$mine" != "$(cat "$public")" ]]; then
  echo "::error::PARAMAXIS_RELEASE_KEY is not the ed25519 key whose public half is $public"
  exit 1
fi
openssl pkeyutl -sign -rawin -keyform DER -inkey <(key) -in "$sums" | base64 | tr -d '\n' >"$sums.sig.part"
echo >>"$sums.sig.part"
mv "$sums.sig.part" "$sums.sig"
# Checked as anyone would check it, with the public key alone.
openssl pkeyutl -verify -rawin -pubin -inkey "$public" -in "$sums" -sigfile <(base64 -d <"$sums.sig") >/dev/null ||
  { echo "::error::SHA256SUMS.txt.sig does not verify by $public"; exit 1; }
echo "signed SHA256SUMS.txt: SHA256SUMS.txt.sig"
