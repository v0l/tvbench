#!/bin/bash
set -uo pipefail

plain=${1:?usage: check-deb.sh plain.deb os.deb}
os=${2:?usage: check-deb.sh plain.deb os.deb}

fail=0
bad() { echo "check-deb: $*" >&2; fail=1; }

plain_list=$(dpkg-deb --contents "$plain") || exit 2
os_list=$(dpkg-deb --contents "$os") || exit 2

os_only_files="usr/bin/tvbench-cec usr/bin/tvbench-net usr/bin/tvbench-splash usr/libexec/tvbench-apt-helper usr/libexec/tvbench-start usr/lib/systemd/system/tvbench-cec.service usr/lib/systemd/system/tvbench-net.service usr/lib/systemd/system/tvbench-splash.service usr/lib/systemd/system/tvbench-apt-helper.path usr/lib/systemd/system/tvbench-first-boot.service"

for f in $os_only_files; do
    grep -q "\./$f\$" <<< "$plain_list" && bad "the plain deb contains $f"
    grep -q "\./$f\$" <<< "$os_list" || bad "the OS deb lacks $f"
done

grep -q "\./usr/bin/tvbench\$" <<< "$plain_list" || bad "the plain deb lacks usr/bin/tvbench"
grep -q "\./usr/bin/tvbench\$" <<< "$os_list" || bad "the OS deb lacks usr/bin/tvbench"

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
dpkg-deb --extract "$plain" "$work/plain"
dpkg-deb --extract "$os" "$work/os"

markers="nmcli tvbench-cec"
for m in $markers; do
    if [ "$(strings -a "$work/plain/usr/bin/tvbench" | grep -c -- "$m")" -gt 0 ]; then
        bad "the plain tvbench binary contains the string $m"
    else
        echo "plain tvbench binary: no $m"
    fi
    if [ "$(strings -a "$work/os/usr/bin/tvbench" | grep -c -- "$m")" -gt 0 ]; then
        echo "os tvbench binary: has $m"
    else
        bad "the OS tvbench binary lacks the string $m"
    fi
done

plain_info=$(dpkg-deb --info "$plain")
os_info=$(dpkg-deb --info "$os")
grep -q 'Conflicts: tvbench-os' <<< "$plain_info" || bad "the plain deb does not conflict with tvbench-os"
grep -q 'Conflicts: tvbench$' <<< "$os_info" || bad "the OS deb does not conflict with tvbench"

for deb in "$plain" "$os"; do
    ctl=$work/ctl-$(basename "$deb")
    dpkg-deb --control "$deb" "$ctl"
    for s in preinst prerm postrm triggers; do
        [ ! -e "$ctl/$s" ] || bad "$(basename "$deb") has a $s script, packages ship static files only"
    done
    if [ -e "$ctl/postinst" ]; then
        extra=$(grep -vE '^(#!/bin/sh|set -e|if \[ "\$1" = configure \]; then|    systemd-sysusers tvbench\.conf|    systemd-tmpfiles --create tvbench\.conf|fi|exit 0|)$' "$ctl/postinst" || true)
        [ -z "$extra" ] || bad "$(basename "$deb") postinst does more than sysusers and tmpfiles: $extra"
    fi
done

for side in plain os; do
    deb=${!side}
    depends=" $(dpkg-deb --field "$deb" Depends | tr -d ',') "
    for bin in "$work/$side"/usr/bin/* "$work/$side"/usr/libexec/*; do
        [ -f "$bin" ] || continue
        for lib in $(readelf -d "$bin" 2> /dev/null | sed -n 's/.*(NEEDED).*\[\(lib\(av\|sw\)[a-z]*\.so\.[0-9]*\)\]/\1/p'); do
            pkg=${lib/.so./}
            [[ $depends == *" $pkg "* ]] || bad "$(basename "$deb"): $(basename "$bin") needs $lib but Depends lacks $pkg"
        done
    done
done

exit "$fail"
