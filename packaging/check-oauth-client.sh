#!/bin/sh
# Stops a build for a store when CloudDrop's own Google, OneDrive or Dropbox client is not in
# it: people could not sign in, and those who are signed in would lose their uploads until the
# next version. Run in the source folder. Prints only what is missing, never a value.
#
# The clients come from packaging/oauth-client.env (packaging/set-oauth-client.sh writes it).
# A build that is meant to be without them (a test build, a build for yourself) says so with
# CLOUDDROP_WITHOUT_OAUTH_CLIENT=1, or, because snapcraft doesn't pass variables on to the
# container it builds in, with an empty file packaging/without-oauth-client.
set -eu
[ "${CLOUDDROP_WITHOUT_OAUTH_CLIENT:-}" != 1 ] || exit 0
[ ! -e packaging/without-oauth-client ] || exit 0
missing=
if [ -f packaging/oauth-client.env ]; then
    grep -Eq '^CLOUDDROP_CLIENT_ID=.+' packaging/oauth-client.env &&
        grep -Eq '^CLOUDDROP_CLIENT_SECRET=.+' packaging/oauth-client.env || missing="$missing Google"
    for p in onedrive dropbox; do
        grep -Eq "^CLOUDDROP_OAUTH_CLIENTS=(.*,)?$p=[^,]+" packaging/oauth-client.env || missing="$missing $p"
    done
    [ -n "$missing" ] || exit 0
    echo "error: packaging/oauth-client.env has no client for:$missing" >&2
else
    echo "error: there is no packaging/oauth-client.env, so nobody could sign in to Google Drive, OneDrive or Dropbox" >&2
fi
echo "Write it with packaging/set-oauth-client.sh. For a build without these sign-ins, on purpose, set" >&2
echo "CLOUDDROP_WITHOUT_OAUTH_CLIENT=1 or create the empty file packaging/without-oauth-client." >&2
exit 1
