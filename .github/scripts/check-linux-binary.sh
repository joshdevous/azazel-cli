#!/bin/sh
# Fails when a Linux release binary needs a newer glibc than allowed, or a shared library that a
# server may not have (the graphics libraries of screen capture, for one).
#   .github/scripts/check-linux-binary.sh target/x86_64-unknown-linux-gnu/dist/azazel [max glibc, default 2.36]
set -eu
bin="$1"
max="${2:-2.36}"
status=0

needed=$(readelf -d "$bin" | sed -n 's/.*(NEEDED).*\[\(.*\)\]/\1/p')
echo "needs: $(echo $needed)"
for lib in $needed; do
    case "$lib" in
        libc.so.*|libm.so.*|libgcc_s.so.*|libstdc++.so.*|libdl.so.*|libpthread.so.*|librt.so.*|libutil.so.*|ld-linux*) ;;
        *) echo "error: $bin needs $lib, which a server may not have" >&2; status=1 ;;
    esac
done

newest=$(objdump -T "$bin" | grep -o 'GLIBC_[0-9][0-9.]*' | sed 's/^GLIBC_//' | sort -Vu | tail -1)
echo "newest glibc symbol: ${newest:-none} (allowed: $max)"
if [ -n "$newest" ] && [ "$(printf '%s\n%s\n' "$newest" "$max" | sort -V | tail -1)" != "$max" ]; then
    echo "error: $bin needs GLIBC_$newest, newer than $max" >&2
    status=1
fi
exit $status
