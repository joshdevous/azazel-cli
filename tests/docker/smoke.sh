#!/usr/bin/env bash
# Starts the azazel image with a throwaway account, waits until it is healthy, signs in over HTTP and
# checks what the account may reach. Used by the `docker` job of ci.yml; run it by hand with
#   docker build -t azazel:ci . && bash tests/docker/smoke.sh azazel:ci
set -euo pipefail

image=${1:?usage: smoke.sh <image>}
port=${PORT:-17420}
name=azazel-smoke-$$
url=http://127.0.0.1:$port
user=smoke
# Made fresh for each run; it never leaves this machine and the container is removed at the end.
password=$(head -c 24 /dev/urandom | od -An -tx1 | tr -d ' \n')
jar=$(mktemp)

cleanup() {
  status=$?
  if [ "$status" -ne 0 ]; then
    echo "--- container log" >&2
    docker logs "$name" >&2 || true
  fi
  docker rm -f "$name" > /dev/null 2>&1 || true
  rm -f "$jar"
  exit "$status"
}
trap cleanup EXIT

fail() { echo "smoke test failed: $*" >&2; exit 1; }

# The password goes in through the environment, not the command line.
AZAZEL_ADMIN_PASSWORD=$password docker run -d --name "$name" -p "127.0.0.1:$port:7420" \
  -e AZAZEL_ADMIN_USER="$user" -e AZAZEL_ADMIN_PASSWORD \
  -e AZAZEL_SERVE__PUBLIC_URL="$url" \
  "$image" azazel serve --insecure-http > /dev/null

for _ in $(seq 1 60); do
  curl -fsS "$url/health" > /dev/null 2>&1 && break
  [ "$(docker inspect -f '{{.State.Running}}' "$name")" = true ] || fail "the container stopped"
  sleep 1
done
curl -fsS "$url/health" | grep -q '"ok":true' || fail "/health did not answer"

# The image's own HEALTHCHECK: checked every 2 seconds in the first 10 seconds, then every 30.
for _ in $(seq 1 90); do
  health=$(docker inspect -f '{{.State.Health.Status}}' "$name")
  [ "$health" = healthy ] && break
  sleep 1
done
[ "$health" = healthy ] || fail "the container is $health, not healthy"

# A build without the web page embeds a one-page placeholder (crates/azazel-remote/build.rs).
page=$(curl -fsS "$url/") || fail "/ did not answer"
case $page in *"was not built into this binary"*) fail "the image serves the placeholder page, not the web page" ;; esac

code() { curl -s -o /dev/null -w '%{http_code}' "$@"; }
post=(-X POST -H 'X-Azazel: 1' -H "Origin: $url" -H 'Content-Type: application/json')

[ "$(code "$url/api/me")" = 401 ] || fail "/api/me without a sign-in is not 401"
[ "$(code "${post[@]}" -d "{\"user\":\"$user\",\"password\":\"not-the-password\"}" "$url/api/login")" = 401 ] \
  || fail "a wrong password is not 401"
[ "$(code -c "$jar" "${post[@]}" -d "{\"user\":\"$user\",\"password\":\"$password\"}" "$url/api/login")" = 200 ] \
  || fail "the account cannot sign in"
[ "$(code -b "$jar" "$url/api/me")" = 200 ] || fail "/api/me after signing in is not 200"
curl -fsS -b "$jar" "$url/api/me" | grep -q '"access":"control"' || fail "the account is not the owner"
[ "$(code "$url/api/me")" = 401 ] || fail "/api/me without the cookie is not 401"
echo "smoke test passed: $image"
