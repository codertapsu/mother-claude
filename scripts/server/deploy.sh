#!/usr/bin/env bash
# Put an image built by build.sh on a Linux server and run it in place of
# the container there (docs/SERVER.md "Updating"):
#
#   scripts/server/deploy.sh user@host [IMAGE]     # IMAGE: HEAD's by default
#   scripts/server/deploy.sh user@host --rollback  # the container before, back
#
# NAME is the container (mother-claude-api by default); its data — the
# sign-in, the API's key, the clients' conversations — is the volume
# VOLUME (NAME by default) and survives every update. Its settings are
# ~/NAME/server.env on the server (0600, the container's environment),
# written at the first deploy (GROUP_CLIENTS_BY: none, ip, key, user or
# header; none by default) and kept after: edit it there and deploy again.
# MEMORY (1g) and CPUS (1) cap the container.
#
# The container it replaces stays, stopped, as NAME-previous until the next
# deploy: --rollback starts it again. Nothing else on the server is touched:
# no prune, no other container, no daemon restart.
set -euo pipefail

host=${1:?usage: deploy.sh user@host [IMAGE | --rollback]}
name=${NAME:-mother-claude-api}
volume=${VOLUME:-$name}
group=${GROUP_CLIENTS_BY:-none}
memory=${MEMORY:-1g}
cpus=${CPUS:-1}
case "$group" in none | ip | key | user | header) ;; *)
  echo "GROUP_CLIENTS_BY is none, ip, key, user or header" >&2; exit 2 ;;
esac
for v in "$name" "$volume"; do
  [[ "$v" =~ ^[a-zA-Z0-9][a-zA-Z0-9_.-]*$ ]] || { echo "not a container or volume name: $v" >&2; exit 2; }
done

mode=deploy
image=${2:-}
if [ "$image" = --rollback ]; then
  mode=rollback image=-
elif [ -z "$image" ]; then
  image="mother-claude-server:$(git rev-parse --short=7 HEAD)"
fi

if [ "$mode" = deploy ]; then
  docker image inspect "$image" >/dev/null || { echo "no image $image: run scripts/server/build.sh" >&2; exit 1; }
  echo "== $image to $host"
  t0=$(date +%s)
  docker save "$image" | gzip -1 | ssh "$host" 'gunzip | docker load'
  echo "== loaded in $(($(date +%s) - t0)) s"
fi

quoted=$(printf '%q ' "$mode" "$name" "$volume" "$image" "$group" "$memory" "$cpus")
# shellcheck disable=SC2029 # expanded here on purpose: its arguments, quoted
ssh "$host" "bash -s -- $quoted" <<'REMOTE'
set -euo pipefail
mode=$1 name=$2 volume=$3 image=$4 group=$5 memory=$6 cpus=$7
exists() { docker container inspect "$1" >/dev/null 2>&1; }
image_of() { docker container inspect --format '{{.Image}}' "$1"; }
# Only an image with this label has `mother-claude-server status`: an older
# one's binary ignores its arguments and would start a second server on
# the same data.
LABEL='{{index .Config.Labels "dev.motherclaude.server-commands"}}'
has_commands() { [ "$(docker container inspect --format "$LABEL" "$1" 2>/dev/null)" = 1 ]; }

wait_up() { # until its API runs
  local out=""
  for _ in $(seq 1 40); do
    out=$(docker exec "$name" mother-claude-server status 2>&1 || true)
    grep -q 'running on' <<<"$out" && return 0
    sleep 3
  done
  echo "$out"
  echo "its API did not start in 2 minutes:"; docker logs --tail 30 "$name" 2>&1; return 1
}
report() {
  if docker exec "$name" mother-claude-server status --check; then
    echo "== ready"
  else
    echo "== NOT ready (see above); roll back with: scripts/server/deploy.sh <host> --rollback"
    return 1
  fi
}
grouped_as_set() { # its API groups its clients as its settings say
  local want got
  want=$(sed -n 's/^MOTHER_CLAUDE_BRIDGE_GROUP_CLIENTS_BY=//p' "$1" | tail -n 1 | tr -d ' \r')
  got=$(docker exec "$name" mother-claude-server status 2>/dev/null | sed -n 's/.*clients grouped by: //p' | tail -n 1)
  if [ "$got" != "${want:-none}" ]; then
    echo "== its API groups clients by ${got:-?}, not ${want:-none} as $1 says"
    return 1
  fi
  echo "== clients grouped by: $got"
}

if [ "$mode" = rollback ]; then
  exists "$name-previous" || { echo "there is no $name-previous to go back to"; exit 1; }
  failed=""
  if exists "$name"; then
    failed=$(image_of "$name")
    docker rm -f "$name" >/dev/null
  fi
  docker rename "$name-previous" "$name"
  docker update --restart unless-stopped "$name" >/dev/null
  docker start "$name" >/dev/null
  echo "== $name is the container before again ($(docker container inspect --format '{{.Config.Image}}' "$name"))"
  [ -n "$failed" ] && docker rmi "$failed" >/dev/null 2>&1 || true
  if ! has_commands "$name"; then
    sleep 20
    echo "== its image predates \`mother-claude-server status\`: its log instead"
    docker logs --tail 20 "$name" 2>&1
    exit
  fi
  wait_up && report
  exit
fi

[ "$(docker image inspect --format "$LABEL" "$image")" = 1 ] \
  || { echo "$image predates mother-claude-server's commands: not deploying it"; exit 1; }

# Its settings, kept on the server.
dir=$HOME/$name
settings=$dir/server.env
if [ ! -f "$settings" ]; then
  install -d -m 700 "$dir"
  umask 077
  cat > "$settings" <<EOF
# The environment of the $name container (docs/SERVER.md "Settings").
# Edit and deploy again: scripts/server/deploy.sh <host>
MOTHER_CLAUDE_BRIDGE_AUTOSTART=1
MOTHER_CLAUDE_API_SPARES=1
MOTHER_CLAUDE_BRIDGE_CWD=/home/mc/work
MOTHER_CLAUDE_BRIDGE_GROUP_CLIENTS_BY=$group
EOF
  echo "== settings written: $settings"
fi
echo "== settings ($settings):"; grep -v '^#' "$settings" | sed 's/^/   /'

free=$(df -Pk /var/lib/docker | awk 'NR==2 {print int($4/1048576)}')
[ "$free" -ge 2 ] || { echo "only ${free} GB free for Docker: not deploying"; exit 1; }

# The one before the one before goes, with its image.
if exists "$name-previous"; then
  old=$(image_of "$name-previous")
  docker rm -f "$name-previous" >/dev/null
  docker rmi "$old" >/dev/null 2>&1 || true
fi
if exists "$name"; then
  echo "== stopping $name ($(docker container inspect --format '{{.Config.Image}}' "$name"))"
  docker stop -t 30 "$name" >/dev/null
  docker rename "$name" "$name-previous"
  docker update --restart no "$name-previous" >/dev/null
fi
docker run -d --name "$name" --network host --restart unless-stopped \
  --memory "$memory" --memory-swap "$memory" --cpus "$cpus" --cpu-shares 256 \
  --pids-limit 1024 --oom-score-adj 500 \
  --security-opt no-new-privileges:true --cap-drop ALL \
  --log-opt max-size=10m --log-opt max-file=3 \
  --env-file "$settings" -v "$volume:/home/mc" "$image" >/dev/null
echo "== $name runs $image"
wait_up || exit 1
echo "== its listeners:"
ss -ltnp | grep -E ':(5612|6725)\b' | awk '{print "   " $4}' || true
grouped_as_set "$settings" || exit 1
report
REMOTE
