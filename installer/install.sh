#!/usr/bin/env bash
set -euo pipefail

project_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
prefix="${PREFIX:-${HOME}/.local}"
data_dir="${PARTNEST_DATA_DIR:-${HOME}/.local/share/partnest}"
binary_source="${PARTNEST_BINARY:-${project_dir}/target/release/partnest}"
desktop_dir="${DESKTOP_DIR:-${prefix}/share/applications}"
install_service=false
binary_is_explicit=false

usage() {
    cat <<'EOF'
Usage: installer/install.sh [--prefix DIR] [--data-dir DIR] [--binary FILE] [--service]

Installs PartNest without downloading dependencies or files.
If --binary is omitted, target/release/partnest is used. When it does not
exist, cargo build --release --locked is attempted from the project directory.
The --service option installs and enables a systemd user service for the local
web daemon.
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
        --binary)
            [[ $# -ge 2 ]] || { echo "missing value for --binary" >&2; exit 2; }
            binary_source="$2"
            binary_is_explicit=true
            shift 2
            ;;
        --service)
            install_service=true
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

if [[ "$binary_is_explicit" == false ]]; then
    command -v cargo >/dev/null 2>&1 || {
        echo "cargo is required when installing from the source tree." >&2
        exit 1
    }
    echo "Building the current PartNest source in release mode..."
    (cd "$project_dir" && cargo build --release --locked)
elif [[ ! -x "$binary_source" ]]; then
    echo "PartNest binary not found and --binary was provided: $binary_source" >&2
    exit 1
fi

[[ -x "$binary_source" ]] || {
    echo "PartNest binary not found: $binary_source" >&2
    exit 1
}

bin_dir="${prefix}/bin"
mkdir -p "$bin_dir" "$desktop_dir" "$data_dir"
install -m 0755 "$binary_source" "${bin_dir}/partnest"

"${bin_dir}/partnest" --data-dir "$data_dir" init >/dev/null

cat > "${desktop_dir}/partnest.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=PartNest
Comment=Offline electronic component inventory
Exec="${bin_dir}/partnest" --data-dir "${data_dir}" tui
Terminal=true
Categories=Development;Electronics;
EOF

if [[ "$install_service" == true ]]; then
    command -v systemctl >/dev/null 2>&1 || {
        echo "systemctl is required for --service." >&2
        exit 1
    }
    service_dir="${XDG_CONFIG_HOME:-${HOME}/.config}/systemd/user"
    mkdir -p "$service_dir"
    sed \
        -e "s|%h/.local/bin/partnest|${bin_dir}/partnest|g" \
        -e "s|%h/.local/share/partnest|${data_dir}|g" \
        "${project_dir}/installer/partnest.service" \
        > "${service_dir}/partnest.service"
    systemctl --user daemon-reload
    systemctl --user enable --now partnest.service
    echo "PartNest daemon enabled as a systemd user service"
fi

echo "PartNest installed at ${bin_dir}/partnest"
echo "Data directory: ${data_dir}"
echo "Start with: ${bin_dir}/partnest --data-dir ${data_dir} tui"
echo "Web interface: http://127.0.0.1:8080"
