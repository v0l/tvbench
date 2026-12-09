#!/bin/bash
mode=$(sed -n 's/.*tvbench.proof=\([a-z]*\).*/\1/p' /proc/cmdline)
out=/dev/console
say() { echo "PROOF: $*" > $out; }
until mountpoint -q /data && mountpoint -q /boot; do sleep 1; done
case $mode in
crash)
    for i in 1 2 3 4 5; do
        until pid=$(systemctl show tvbench.service -p MainPID --value) && [ "$pid" != 0 ] && [ -n "$pid" ]; do sleep 0.5; done
        sleep 4
        say "kill -SEGV $pid (crash $i)"
        kill -SEGV "$pid"
        sleep 3
    done
    sleep 8
    say "tvbench.service state: $(systemctl show tvbench.service -p ActiveState,Result,NRestarts | tr '\n' ' ')"
    say "launcher-crashes.txt:"
    grep -E '^(===|service_result|exit_code|exit_status|restarts_so_far)' /data/tvbench/diag/launcher-crashes.txt > $out
    say "last 8 lines of the last journal block:"
    tail -8 /data/tvbench/diag/launcher-crashes.txt > $out
    say "boot mirror:"
    ls -l /boot/tvbench-diag > $out
    say "launcher-stops-total: $(wc -l < /data/tvbench/diag/launcher-stops-total)"
    say "cores: $(ls /data/tvbench/diag/cores 2>&1 | tr '\n' ' ')"
    say "core helper by hand: $(ls -l /usr/libexec/tvbench-core) $(echo x | /usr/libexec/tvbench-core manual 1 2 2>&1; ls -l /data/tvbench/diag/cores 2>&1)"
    say "core_pattern: $(cat /proc/sys/kernel/core_pattern) limit: $(grep -i core /proc/$(systemctl show tvbench.service -p MainPID --value)/limits 2>&1)"
    say "journal dir: $(ls /data/log/journal 2>&1 | tr '\n' ' ')"
    sync
    say done
    ;;
dump)
    sleep 5
    for f in /data/tvbench/diag/boot-*.txt; do
        say "$f"
        head -14 "$f" > $out
    done
    say "mirror /boot/tvbench-diag/last-boot.txt:"
    head -4 /boot/tvbench-diag/last-boot.txt > $out
    say done
    ;;
esac
