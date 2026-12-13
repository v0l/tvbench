#!/bin/bash
set -uo pipefail

repo=$(cd "$(dirname "$0")/.." && pwd)
script=$repo/scripts/avr-status.sh
fail=0
check() {
    local name=$1
    shift
    if "$@" > /dev/null 2>&1; then
        echo "ok   $name"
    else
        echo "FAIL $name"
        fail=1
    fi
}

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cat > "$work/nc" <<'EOF'
#!/bin/bash
cat > "$AVR_SENT"
printf 'MSDOLBY AUDIO-DD+\r\n'
EOF
chmod +x "$work/nc"

prints_the_one_line_reply() {
    [ "$(AVR_SENT=$work/sent AVR_NC=$work/nc "$script" receiver.example)" = "MSDOLBY AUDIO-DD+" ]
}

sends_only_the_mode_query() {
    AVR_SENT=$work/sent AVR_NC=$work/nc "$script" receiver.example > /dev/null
    [ "$(tr -d '\r' < "$work/sent")" = "MS?" ]
}

refuses_anything_that_is_not_a_host() {
    ! "$script" "" 2> /dev/null &&
        ! "$script" "-x" 2> /dev/null &&
        ! "$script" "host;PWON" 2> /dev/null &&
        ! "$script" "PWON host" 2> /dev/null
}

fails_when_nothing_answers() {
    printf '#!/bin/bash\ncat > /dev/null\n' > "$work/silent"
    chmod +x "$work/silent"
    ! AVR_NC=$work/silent "$script" receiver.example 2> /dev/null
}

check "prints the one line reply" prints_the_one_line_reply
check "sends only the mode query" sends_only_the_mode_query
check "refuses anything that is not a host" refuses_anything_that_is_not_a_host
check "fails when nothing answers" fails_when_nothing_answers
exit "$fail"
