#!/usr/bin/env bash
set -euo pipefail

prefix="${PREFIX:-${HOME}/.local}"
data_dir="${PARTNEST_DATA_DIR:-${HOME}/.local/share/partnest}"
purge_data=false
remove_service=false

usage() {
    cat <<'EOF'
Usage: installer/uninstall.sh [--prefix DIR] [--data-dir DIR] [--purge-data] [--service]

Removes the PartNest executable and desktop entry.
The database and application data are preserved unless --purge-data is used.
EOF
}

while (($# > 0)); do
    case "$1" in
        --prefix)
            [[ $# -ge 2 ]] || { echo "missing value for --prefix" >&2; exit 2; }
            prefix="$2"
            shift 2
            ;;
        --data-dir)
            [[ $# -ge 2 ]] || { echo "missing value for --data-dir" >&2; exit 2; }
            data_dir="$2"
            shift 2
            ;;
        --purge-data)
            purge_data=true
            shift
            ;;
        --service)
            remove_service=true
            shift
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            echo "unknown option: $1" >&2
            usage >&2
            exit 2
            ;;
    esac
done

rm -f "${prefix}/bin/partnest" "${prefix}/share/applications/partnest.desktop"

if [[ "$remove_service" == true ]]; then
    if command -v systemctl >/dev/null 2>&1; then
        systemctl --user disable --now partnest.service 2>/dev/null || true
    fi
    rm -f "${XDG_CONFIG_HOME:-${HOME}/.config}/systemd/user/partnest.service"
fi

if [[ "$purge_data" == true ]]; then
    if [[ -d "$data_dir" ]]; then
        rm -rf -- "$data_dir"
    fi
    echo "PartNest data removed: ${data_dir}"
else
    echo "PartNest data preserved: ${data_dir}"
fi

echo "PartNest uninstalled from ${prefix}"
