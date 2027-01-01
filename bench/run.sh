#!/usr/bin/env bash
# spawn-databuilder vs mockdata vs a Faker script, each in a Linux container writing to a Docker volume.
# Usage: bash bench/run.sh            (needs Docker; builds everything inside containers)
set -euo pipefail
export MSYS_NO_PATHCONV=1
ROOT="$(cd "$(dirname "$0")/.." && (pwd -W 2>/dev/null || pwd))"
MOCKDATA_REF="${MOCKDATA_REF:-main}"
docker volume create db-bin >/dev/null
docker volume create db-out >/dev/null

echo "## build spawn-databuilder" >&2
docker run --rm -v "$ROOT:/src:ro" -v db-bin:/bin-vol rust:slim sh -c \
  'cp -r /src/Cargo.toml /src/Cargo.lock /src/src /src/docs /tmp/ && cd /tmp && cargo build --release --locked -q --features unattended && cp target/release/spawn-databuilder /bin-vol/'

echo "## build images" >&2
docker build -q -t db-bench-mockdata --build-arg REF="$MOCKDATA_REF" - >/dev/null <<'DOCKER'
FROM node:24
ARG REF
RUN git clone --depth 1 --branch "$REF" https://github.com/leapbase/mockdata /m
WORKDIR /m
RUN npm install --no-audit --no-fund && npm run build && git rev-parse HEAD > /m/COMMIT
DOCKER
docker build -q -t db-bench-python - >/dev/null <<'DOCKER'
FROM python:3.13-slim
RUN pip install --no-cache-dir faker
DOCKER

py() { docker run --rm --network none -v "$ROOT/bench:/bench:ro" -v db-bin:/bin-vol -v db-out:/out db-bench-python "$@"; }
peak='cat /sys/fs/cgroup/memory.peak'
echo "mockdata commit: $(docker run --rm db-bench-mockdata cat /m/COMMIT)"
echo "faker: $(py pip show faker 2>/dev/null | sed -n 's/^Version: //p')"
echo "tool,scale,run,seconds,peak_mb,check"
for scale in 0.1 1; do
  for run in 1 2 3; do
    py rm -rf /out/db /out/md /out/fk
    py mkdir -p /out/db /out/md /out/fk

    r=$(py sh -c "python /bench/run_service.py /out/db/run $scale; echo \" \$($peak)\"")
    echo "spawn-databuilder,$scale,$run,${r% *},$(( ${r#* } / 1048576 )),\"$(py python /bench/check.py /out/db/run)\""

    # mockdata has no --rows flag on generate, so the schema is scaled with sed
    r=$(docker run --rm --network none -v "$ROOT/bench:/bench:ro" -v db-out:/out db-bench-mockdata sh -c \
      "awk -v s=$scale '/^ +rows:/{sub(/[0-9]+/, int(\$2*s))}1' /bench/shop.mockdata.yaml > /tmp/s.yaml; a=\$(date +%s.%N); node /m/packages/cli/dist/bin.js generate /tmp/s.yaml -o /out/md -f csv >/dev/null || exit 1; b=\$(date +%s.%N); echo \"\$(echo \$a \$b | awk '{printf \"%.2f\", \$2-\$1}') \$($peak)\"" 2>&1 | tail -1) || r="FAILED 0"
    echo "mockdata,$scale,$run,${r% *},$(( ${r#* } / 1048576 )),\"$(py python /bench/check.py /out/md 2>&1 | tail -1)\""

    r=$(py sh -c "a=\$(date +%s.%N); python /bench/faker_shop.py /out/fk $scale; b=\$(date +%s.%N); echo \"\$(echo \$a \$b | awk '{printf \"%.2f\", \$2-\$1}') \$($peak)\"")
    echo "faker-script,$scale,$run,${r% *},$(( ${r#* } / 1048576 )),\"$(py python /bench/check.py /out/fk)\""
  done
done
docker volume rm db-out db-bin >/dev/null
