#!/usr/bin/env bash
set -euo pipefail

source_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
prefix="${PREFIX:-${HOME}/.local}"
data_dir="${PARTNEST_DATA_DIR:-${HOME}/Library/Application Support/PartNest}"

if [[ ! -x "${source_dir}/partnest" ]]; then
    echo "PartNest binary not found in ${source_dir}" >&2
    exit 1
fi

mkdir -p "${prefix}/bin" "${data_dir}"
install -m 0755 "${source_dir}/partnest" "${prefix}/bin/partnest"
"${prefix}/bin/partnest" --data-dir "${data_dir}" init >/dev/null

echo "PartNest installed at ${prefix}/bin/partnest"
echo "Data directory: ${data_dir}"
echo "Start with: ${prefix}/bin/partnest --data-dir \"${data_dir}\" tui"
