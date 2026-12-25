#!/usr/bin/env bash
# GPG signatures of a release, for checking downloads with the tools Linux has:
#
#   PARAMAXIS_GPG_KEY=… packaging/sign-gpg.sh debs <folder>   each .deb, in place (as debsigs does)
#   PARAMAXIS_GPG_KEY=… packaging/sign-gpg.sh sums <folder>   SHA256SUMS.txt.asc beside SHA256SUMS.txt
#
# `debs` comes before the checksums are made, `sums` after. The key is an
# armoured private key without a passphrase, a secret of the `release`
# environment. It comes in through the environment only and is kept in a key
# ring that goes when this ends. What it signs must verify by the public key in
# the repository, packaging/release-gpg.asc, or this fails. Without the secret
# nothing is signed, that is said, and the release goes on.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
public="$root/packaging/release-gpg.asc"
what="${1:-}"
dir="${2:-}"
if [[ "$what" != debs && "$what" != sums ]] || [[ ! -d "$dir" ]]; then
  echo "usage: packaging/sign-gpg.sh debs|sums <folder>" >&2
  exit 2
fi
if [[ -z "${PARAMAXIS_GPG_KEY:-}" ]]; then
  echo "::warning::PARAMAXIS_GPG_KEY is not set, so there is no GPG signature ($what)"
  exit 0
fi
[[ -s "$public" ]] || { echo "::error::$public is not there: nobody could check the signature"; exit 1; }

work="$(mktemp -d)"
end() {
  gpgconf --homedir "$work/secret" --kill all 2>/dev/null || true
  rm -rf "${work:?}"
}
trap end EXIT
mkdir -m 700 "$work/secret" "$work/check"
printf '%s\n' "$PARAMAXIS_GPG_KEY" | gpg --homedir "$work/secret" --batch --quiet --import 2>/dev/null ||
  { echo "::error::PARAMAXIS_GPG_KEY is not a private key gpg can read"; exit 1; }
unset PARAMAXIS_GPG_KEY
gpg --homedir "$work/check" --batch --quiet --import "$public"

# sign FILE SIGNATURE [gpg option]: made, then checked by the public key alone.
sign() {
  gpg --homedir "$work/secret" --batch --yes --pinentry-mode loopback --passphrase '' --digest-algo SHA512 \
    ${3:+"$3"} --detach-sign -o "$2" "$1"
  gpg --homedir "$work/check" --batch --quiet --verify "$2" "$1" 2>/dev/null ||
    { echo "::error::the signature of $(basename "$1") does not verify by $public"; exit 1; }
}

if [[ "$what" == sums ]]; then
  sign "$dir/SHA256SUMS.txt" "$dir/SHA256SUMS.txt.asc" --armor
  echo "signed SHA256SUMS.txt: SHA256SUMS.txt.asc"
  exit 0
fi

found=0
for deb in "$dir"/*.deb; do
  [[ -f "$deb" ]] || continue
  found=1
  # The three parts of a .deb, in order, and nothing else.
  mapfile -t parts < <(ar t "$deb")
  if [[ ${#parts[@]} != 3 || "${parts[0]}" != debian-binary || "${parts[1]}" != control.tar* || "${parts[2]}" != data.tar* ]]; then
    echo "::error::$(basename "$deb") is not an unsigned .deb: ${parts[*]}"
    exit 1
  fi
  for part in "${parts[@]}"; do ar p "$deb" "$part"; done >"$work/parts"
  sign "$work/parts" "$work/_gpgorigin"
  cp "$deb" "$work/signed.deb"
  ar q "$work/signed.deb" "$work/_gpgorigin"
  cat "$work/signed.deb" >"$deb"
  echo "signed $(basename "$deb")"
done
[[ $found == 1 ]] || { echo "::error::no .deb in $dir"; exit 1; }
