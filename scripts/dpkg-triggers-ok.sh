#!/bin/bash

dpkg_triggers_ok() {
    local oneshot_present=$1
    awk -v oneshot="$oneshot_present" '
        function finish() {
            if (pkg == "") return
            if (triggers) any = 1
            if (triggers && status ~ /installed$/) bad = 1
            if (!triggers && status ~ /triggers-(awaited|pending)$/) bad = 1
        }
        /^Package: / { finish(); pkg = $2; status = ""; triggers = 0 }
        /^Status: / { status = $0 }
        /^Triggers-(Awaited|Pending):/ { triggers = 1 }
        END {
            finish()
            if (bad) exit 1
            if (any && oneshot != "yes") exit 1
            exit 0
        }'
}
