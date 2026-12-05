function remove_prefix()
{
    [[ -n "${LEPTON_PREFIX:-}" ]] || return 0
    if is_steamlaunch; then
        local DIR
        for DIR in "$(app_workdir)" "$(data_workdir)"; do
            if [[ -d "${DIR}" ]]; then
                chmod -R 700 "${DIR}"
                rm -rf "${DIR}"
            fi
        done
    else
        prepare_baked_data_for_removal
    fi
    rm -rf "${LEPTON_PREFIX}"
}

if declare -F clear_baked_app_data >/dev/null; then
    eval "stock_clear_baked_app_data() $(declare -f clear_baked_app_data | tail -n +2)"

    function clear_baked_app_data()
    {
        local REASON="$1"
        shift
        if ! is_steamlaunch; then
            stock_clear_baked_app_data "${REASON}" "$@"
            return
        fi
        local KEYSTORE="$(data_mount_path "$@")/misc/keystore"
        local SAVED="$(get_baked_app_data_dir "$@").keystore"
        rm -rf "${SAVED}"
        [[ -d "${KEYSTORE}" ]] && cp -a "${KEYSTORE}" "${SAVED}"
        stock_clear_baked_app_data "${REASON}" "$@"
        if [[ -d "${SAVED}" ]]; then
            mkdir -p "$(dirname -- "${KEYSTORE}")"
            mv "${SAVED}" "${KEYSTORE}"
            println "Kept the Android keystore"
        fi
    }
fi

if declare -F setup_props >/dev/null; then
    eval "stock_setup_props() $(declare -f setup_props | tail -n +2)"

    function setup_props()
    {
        stock_setup_props "$@"
        if is_steamlaunch; then
            printf '%s\n' "qemu.hw.mainkeys=1" >>"$(props_file)"
        fi
    }
fi

function host_gamepads()
{
    local DEV WORDS INDEX STEAM=() OTHER=()
    for DEV in /sys/class/input/event*; do
        read -ra WORDS <"${DEV}/device/capabilities/key" 2>/dev/null || continue
        INDEX=$(( ${#WORDS[@]} - 1 - 304 / 64 ))
        (( INDEX >= 0 )) || continue
        (( (0x${WORDS[INDEX]} >> (304 % 64)) & 1 )) || continue
        if [[ "$(<"${DEV}/device/id/vendor")" == "28de" ]]; then
            STEAM+=("${DEV##*/}")
        else
            OTHER+=("${DEV##*/}")
        fi
    done
    if (( ${#STEAM[@]} )); then
        printf '%s\n' "${STEAM[@]}"
    elif (( ${#OTHER[@]} )); then
        printf '%s\n' "${OTHER[@]}"
    fi
}

function link_gamepads()
{
    local CONTAINER="lepton-${LEPTON_CONTEXT}" LINKED="" STATE ID SCRIPT EVENT
    while kill -0 "$$" 2>/dev/null; do
        ID="$(podman inspect -f '{{if .State.Running}}{{.Id}}{{end}}' "${CONTAINER}" 2>/dev/null || true)"
        if [[ -n "${ID}" ]]; then
            STATE="${ID} $(host_gamepads | tr '\n' ' ')"
            if [[ "${STATE}" != "${LINKED}" ]]; then
                SCRIPT="rm -f /dev/input/host-*;"
                for EVENT in ${STATE#* }; do
                    SCRIPT+=" ln -s /dev/input-host/${EVENT} /dev/input/host-${EVENT};"
                done
                podman exec "${CONTAINER}" /system/bin/sh -c "${SCRIPT}" 2>/dev/null && LINKED="${STATE}"
            fi
        fi
        sleep 2
    done
}

if declare -F setup_mounts >/dev/null && declare -F start_container >/dev/null; then
    eval "stock_setup_mounts() $(declare -f setup_mounts | tail -n +2)"
    eval "stock_start_container() $(declare -f start_container | tail -n +2)"

    function setup_mounts()
    {
        stock_setup_mounts "$@"
        if is_steamlaunch; then
            podman_mount_entry /dev/input /dev/input-host rw
        fi
    }

    function start_container()
    {
        stock_start_container "$@"
        if is_steamlaunch && [[ -z "${GAMEPAD_LINKER_PID:-}" ]]; then
            ( uninherit_lepton_lock; link_gamepads ) &
            GAMEPAD_LINKER_PID=$!
        fi
    }
fi
